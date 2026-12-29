//! The browsers against a fake Chrome: a real process (fake-chrome.sh) that dies as one does, and a DevTools endpoint here.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::{FutureExt, LocalBoxFuture};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use shared::accounts::browser::SHARED_LANE;
use shared::types::{BrowserAction, BrowserFormat, BrowserInput, BrowserState, KeyEvent, MouseButton, MouseEvent, Num};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::{LocalSet, spawn_local};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::*;
use crate::base::json::Json;

/// What Snowkite asked Chrome: the method, its parameters, the session.
type Call = (String, Value, Option<String>);

/// What the page says is at a point of it.
const ELEMENT: &str = r##"{ "tag": "button", "attributes": { "id": "pay" }, "box": { "x": 100, "y": 50, "width": 200, "height": 100 }, "view": { "width": 1000, "height": 500 }, "selector": "#pay" }"##;

/// What the page says has the focus.
#[derive(Clone)]
struct Focused(Rc<Cell<&'static str>>);

impl Default for Focused {
    fn default() -> Self {
        Self(Rc::new(Cell::new("text")))
    }
}

#[derive(Clone, Default)]
struct Fake {
    focused: Focused,
    calls: Rc<RefCell<Vec<Call>>>,
    /// one per connection, the first Snowkite's own
    peers: Rc<RefCell<Vec<mpsc::UnboundedSender<Message>>>>,
    open: Rc<Cell<usize>>,
    targets: Rc<Cell<u32>>,
}

impl Fake {
    /// An event, on Snowkite's own connection.
    fn emit(&self, method: &str, params: Value, session: Option<&str>) {
        let mut message = json!({ "method": method, "params": params });
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        self.peers.borrow()[0].send(Message::text(message.to_string())).unwrap();
    }

    fn methods(&self) -> Vec<String> {
        self.calls.borrow().iter().map(|call| call.0.clone()).collect()
    }

    fn count(&self, method: &str) -> usize {
        self.calls.borrow().iter().filter(|call| call.0 == method).count()
    }

    fn last(&self, method: &str) -> Value {
        self.calls.borrow().iter().rev().find(|call| call.0 == method).map(|call| call.1.clone()).unwrap_or_else(|| panic!("{method} was not asked"))
    }

    async fn serve(self, listener: TcpListener) {
        while let Ok((stream, _)) = listener.accept().await {
            spawn_local(self.clone().answer(stream));
        }
    }

    async fn answer(self, mut stream: TcpStream) {
        let mut head = [0; 2048];
        let read = loop {
            let read = stream.peek(&mut head).await.unwrap();
            if read == 0 || head[..read].windows(4).any(|end| end == b"\r\n\r\n") {
                break read;
            }
            tokio::task::yield_now().await;
        };
        if !String::from_utf8_lossy(&head[..read]).to_lowercase().contains("upgrade: websocket") {
            let _ = stream.read(&mut head).await;
            let body = r#"{"Browser":"Fake/1","webSocketDebuggerUrl":"ws://fake"}"#;
            let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
            return;
        }
        let (mut sink, mut source) = tokio_tungstenite::accept_async(stream).await.unwrap().split();
        let (out, mut queued) = mpsc::unbounded_channel::<Message>();
        self.peers.borrow_mut().push(out.clone());
        self.open.set(self.open.get() + 1);
        spawn_local(async move {
            while let Some(message) = queued.recv().await {
                if sink.send(message).await.is_err() {
                    break;
                }
            }
        });
        while let Some(Ok(message)) = source.next().await {
            let Message::Text(text) = message else { continue };
            self.command(&serde_json::from_str(&text).unwrap(), &out);
        }
        self.open.set(self.open.get() - 1);
    }

    fn command(&self, command: &Value, out: &mpsc::UnboundedSender<Message>) {
        let method = command["method"].as_str().unwrap().to_owned();
        let params = command["params"].clone();
        let session = command["sessionId"].as_str().map(str::to_owned);
        self.calls.borrow_mut().push((method.clone(), params.clone(), session.clone()));
        let say = |message: Value| drop(out.send(Message::text(message.to_string())));
        let created =
            |id: &str, url: &str| say(json!({ "method": "Target.targetCreated", "params": { "targetInfo": { "targetId": id, "type": "page", "url": url, "title": "" } } }));
        let result = match method.as_str() {
            "Target.setDiscoverTargets" => {
                created("T1", "about:blank");
                json!({})
            }
            "Target.createTarget" => {
                self.targets.set(self.targets.get() + 1);
                let id = format!("N{}", self.targets.get());
                created(&id, params["url"].as_str().unwrap());
                json!({ "targetId": id })
            }
            "Target.attachToTarget" => json!({ "sessionId": format!("S-{}", params["targetId"].as_str().unwrap()) }),
            "Target.closeTarget" => {
                say(json!({ "method": "Target.targetDestroyed", "params": { "targetId": params["targetId"] } }));
                json!({})
            }
            "Page.getNavigationHistory" => json!({ "currentIndex": 1, "entries": [{ "id": 10 }, { "id": 11 }, { "id": 12 }] }),
            "Runtime.evaluate" if params["contextId"].is_u64() => json!({ "result": { "value": ELEMENT } }),
            "Runtime.evaluate" => json!({ "result": { "value": self.focused.0.get() } }),
            "Page.getFrameTree" => json!({ "frameTree": { "frame": { "id": "F1" } } }),
            "Page.createIsolatedWorld" => json!({ "executionContextId": 9 }),
            _ => json!({}),
        };
        let mut answer = json!({ "id": command["id"], "result": result });
        if let Some(session) = session {
            answer["sessionId"] = session.into();
        }
        say(answer);
    }
}

type States = Rc<RefCell<Vec<(String, Option<BrowserState>)>>>;

struct Rig {
    folder: tempfile::TempDir,
    fake: Fake,
    browsers: Rc<Browsers>,
    states: States,
}

impl Rig {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        std::fs::write(folder.path().join("port"), format!("{}\n/devtools/browser/fake\n", listener.local_addr().unwrap().port())).unwrap();
        let chrome = folder.path().join("chrome");
        std::os::unix::fs::symlink(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/browser/session/fake-chrome.sh"), &chrome).unwrap();
        let fake = Fake::default();
        spawn_local(fake.clone().serve(listener));
        let states = States::default();
        let seen = states.clone();
        let browsers = Browsers::new(Options {
            chrome: Some(chrome),
            folder: folder.path().join("browsers"),
            on_state: Box::new(move |id, state| seen.borrow_mut().push((id.to_owned(), state.cloned()))),
            log: Box::new(|_, _| {}),
        });
        Self { folder, fake, browsers, states }
    }

    fn flag(&self, name: &str, value: &str) {
        std::fs::write(self.folder.path().join(name), value).unwrap();
    }

    fn pids(&self) -> Vec<i32> {
        std::fs::read_to_string(self.folder.path().join("pids")).unwrap_or_default().lines().map(|line| line.parse().unwrap()).collect()
    }

    /// The Chromes launched and still there.
    fn running(&self) -> usize {
        // SAFETY: signal 0 only asks whether the process is there
        self.pids().into_iter().filter(|pid| unsafe { libc::kill(*pid, 0) } == 0).count()
    }

    /// A browser with its first tab followed.
    async fn followed(&self, id: &str) {
        self.browsers.ensure(id).await.unwrap();
        until(|| self.fake.count("Emulation.setTouchEmulationEnabled") > 0).await;
    }

    fn tabs(&self, id: &str) -> Vec<String> {
        self.browsers.state(id).map(|state| state.tabs.into_iter().map(|tab| tab.id).collect()).unwrap_or_default()
    }

    fn frame(&self, data: &[u8], width: u32, height: u32) {
        self.fake.emit(
            "Page.screencastFrame",
            json!({ "data": STANDARD.encode(data), "metadata": { "deviceWidth": width, "deviceHeight": height }, "sessionId": 7 }),
            Some("S-T1"),
        );
    }
}

async fn until(mut done: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("it never happened");
}

fn run(test: impl Future<Output = ()>) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, test);
}

async fn next(viewer: &mut Viewer) -> Vec<u8> {
    tokio::time::timeout(Duration::from_secs(5), viewer.next()).await.expect("no picture").expect("the stream ended").to_vec()
}

fn mouse(kind: MouseEvent, x: f64, y: f64) -> BrowserInput {
    BrowserInput::Mouse { r#type: kind, x: Num(x), y: Num(y), button: MouseButton::Left, clicks: Num(1.0), modifiers: Num(0.0) }
}

#[test]
fn launches_one_chrome_for_those_who_ask_together() {
    run(async {
        let rig = Rig::new().await;
        let (first, second) = futures_util::join!(rig.browsers.ensure("s1"), rig.browsers.ensure("s1"));
        assert!(Rc::ptr_eq(&first.unwrap(), &second.unwrap()));
        assert_eq!(rig.pids().len(), 1);
        until(|| rig.tabs("s1") == ["T1"]).await;
        assert_eq!(rig.browsers.states().len(), 1);
        let launched = std::fs::read_to_string(rig.folder.path().join("launches")).unwrap();
        assert!(launched.contains("--remote-debugging-port=0") && launched.contains("--user-data-dir="), "{launched}");
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(rig.folder.path().join("browsers/s1")).unwrap().permissions().mode() & 0o777, 0o700);
        rig.browsers.shutdown().await;
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn stops_a_browser_and_removes_a_testers_profile() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        rig.browsers.ensure("s1.1").await.unwrap();
        rig.browsers.stop("s1.1").await;
        rig.browsers.stop("s1").await;
        assert_eq!(rig.running(), 0);
        assert!(rig.browsers.state("s1").is_none());
        assert_eq!(rig.states.borrow().last().unwrap(), &("s1".to_owned(), None));
        until(|| !rig.folder.path().join("browsers/s1.1").exists()).await;
        assert!(rig.folder.path().join("browsers/s1").exists(), "a session keeps its cookies");
        rig.browsers.forget("s1").await;
        assert!(!rig.folder.path().join("browsers/s1").exists());
    });
}

#[test]
fn kills_a_chrome_that_ignores_the_request_to_stop() {
    run(async {
        let rig = Rig::new().await;
        rig.flag("deaf", "");
        rig.browsers.ensure("s1").await.unwrap();
        let asked = tokio::time::Instant::now();
        rig.browsers.stop("s1").await;
        assert!(asked.elapsed() >= Duration::from_secs(3));
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn forgets_a_browser_whose_chrome_dies() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let mut viewer = rig.browsers.watch("s1").await.unwrap();
        // SAFETY: the fake Chrome launched above
        unsafe { libc::kill(rig.pids()[0], libc::SIGKILL) };
        until(|| rig.browsers.state("s1").is_none()).await;
        assert_eq!(next(&mut viewer).await, PICTURE_HEAD.as_bytes());
        assert!(tokio::time::timeout(Duration::from_secs(5), viewer.next()).await.unwrap().is_none(), "the stream ends");
    });
}

#[test]
fn says_why_a_chrome_that_does_not_start_did_not() {
    run(async {
        let rig = Rig::new().await;
        rig.flag("exit", "21");
        assert_eq!(rig.browsers.ensure("s1").await.map(drop).unwrap_err(), "Chrome stopped (21)");
        std::fs::remove_file(rig.folder.path().join("exit")).unwrap();
        rig.browsers.ensure("s1").await.expect("asked again, launched again");
        assert_eq!(idle(&rig).ensure("s1").await.map(drop).unwrap_err(), "no Chrome installed");
        rig.browsers.shutdown().await;
    });
}

fn idle(rig: &Rig) -> Rc<Browsers> {
    Browsers::new(Options { chrome: None, folder: rig.folder.path().join("none"), on_state: Box::new(|_, _| {}), log: Box::new(|_, _| {}) })
}

#[test]
fn gives_up_on_a_chrome_that_never_says_its_port() {
    run(async {
        let rig = Rig::new().await;
        rig.flag("silent", "");
        let starting = spawn_local({
            let browsers = rig.browsers.clone();
            async move { browsers.ensure("s1").await.map(drop) }
        });
        until(|| rig.running() == 1).await;
        tokio::time::pause();
        assert_eq!(starting.await.unwrap().unwrap_err(), "Chrome did not start");
        tokio::time::resume();
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn leaves_no_chrome_when_stopped_while_it_starts() {
    run(async {
        for how in ["stop", "forget", "shutdown"] {
            let rig = Rig::new().await;
            rig.flag("hold", "");
            let starting = spawn_local({
                let browsers = rig.browsers.clone();
                async move { browsers.ensure("s1").await.map(drop) }
            });
            until(|| rig.running() == 1).await;
            match how {
                "stop" => rig.browsers.stop("s1").await,
                "forget" => rig.browsers.forget("s1").await,
                _ => rig.browsers.shutdown().await,
            }
            assert_eq!(rig.running(), 0, "{how}");
            assert!(starting.await.unwrap().is_err(), "{how}");
            assert!(rig.browsers.state("s1").is_none(), "{how}");
            if how == "shutdown" {
                assert!(rig.browsers.ensure("s1").await.is_err(), "nothing is launched once Snowkite stops");
                assert_eq!(rig.pids().len(), 1);
            }
        }
    });
}

#[test]
fn finishes_a_launch_whose_caller_gave_up() {
    run(async {
        let rig = Rig::new().await;
        rig.flag("hold", "");
        assert!(tokio::time::timeout(Duration::from_millis(100), rig.browsers.ensure("s1")).await.is_err());
        until(|| rig.running() == 1).await;
        std::fs::remove_file(rig.folder.path().join("hold")).unwrap();
        until(|| rig.tabs("s1") == ["T1"]).await;
        rig.browsers.ensure("s1").await.unwrap();
        assert_eq!(rig.pids().len(), 1);
        rig.browsers.shutdown().await;
    });
}

#[test]
fn pictures_the_page_only_while_someone_watches() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        assert_eq!(rig.fake.count("Page.startScreencast"), 0);
        let mut viewer = rig.browsers.watch("s1").await.unwrap();
        assert_eq!(next(&mut viewer).await, PICTURE_HEAD.as_bytes());
        until(|| rig.fake.count("Page.startScreencast") == 1).await;
        assert_eq!(rig.fake.last("Page.startScreencast"), json!({ "format": "jpeg", "quality": 75, "maxWidth": 1920, "maxHeight": 1920 }));
        rig.frame(b"one", 1000, 500);
        assert_eq!(next(&mut viewer).await, picture_part(b"one"));
        until(|| rig.fake.count("Page.screencastFrameAck") == 1).await;
        assert_eq!(rig.fake.last("Page.screencastFrameAck"), json!({ "sessionId": 7 }));
        let size = rig.browsers.state("s1").unwrap().size.unwrap();
        assert_eq!((size.width, size.height), (Num(1000.0), Num(500.0)));
        // a second page gets the last picture at once
        let mut second = rig.browsers.watch("s1").await.unwrap();
        next(&mut second).await;
        assert_eq!(next(&mut second).await, picture_part(b"one"));
        drop(second);
        assert_eq!(rig.fake.count("Page.stopScreencast"), 0);
        drop(viewer);
        until(|| rig.fake.count("Page.stopScreencast") == 1).await;
        rig.browsers.shutdown().await;
    });
}

#[test]
fn skips_pictures_a_slow_page_does_not_read() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let mut viewer = rig.browsers.watch("s1").await.unwrap();
        until(|| rig.fake.count("Page.startScreencast") == 1).await;
        for _ in 0..8 {
            rig.frame(&[1; 600_000], 100, 100);
        }
        rig.frame(b"last", 200, 100);
        until(|| rig.browsers.state("s1").unwrap().size.is_some_and(|size| size.width == Num(200.0))).await;
        let mut received = 0;
        while tokio::time::timeout(Duration::from_millis(100), viewer.next()).await.is_ok() {
            received += 1;
        }
        assert_eq!(received, 5, "the headers, then pictures until 2 MB wait");
        rig.frame(b"after", 200, 100);
        assert_eq!(next(&mut viewer).await, picture_part(b"after"), "read again, pictured again");
        rig.browsers.shutdown().await;
    });
}

#[test]
fn passes_clicks_and_keys_on_to_the_page() {
    run(async {
        let rig = Rig::new().await;
        rig.browsers.input("s1", mouse(MouseEvent::Pressed, 0.5, 0.5)).await.unwrap();
        assert!(rig.pids().is_empty(), "input launches nothing");
        rig.followed("s1").await;
        rig.browsers.input("s1", mouse(MouseEvent::Pressed, 0.5, 0.25)).await.unwrap();
        assert_eq!(rig.fake.last("Input.dispatchMouseEvent"), json!({ "type": "mousePressed", "x": 960, "y": 270, "button": "left", "clickCount": 1, "modifiers": 0 }));
        assert!(!rig.browsers.state("s1").unwrap().typing);
        rig.browsers.input("s1", mouse(MouseEvent::Released, 0.5, 0.25)).await.unwrap();
        assert!(rig.browsers.state("s1").unwrap().typing);
        // a view learns that the field was looked at again, and whether it takes a password
        let told = || serde_json::to_value(rig.browsers.state("s1").unwrap()).unwrap();
        assert_eq!((&told()["password"], &told()["typingChecks"]), (&json!(false), &json!(1)));
        rig.fake.focused.0.set("password");
        rig.browsers.input("s1", mouse(MouseEvent::Released, 0.5, 0.25)).await.unwrap();
        assert_eq!((&told()["typing"], &told()["password"], &told()["typingChecks"]), (&json!(true), &json!(true), &json!(2)));
        rig.browsers.input("s1", BrowserInput::Wheel { x: Num(0.0), y: Num(1.0), dx: Num(3.0), dy: Num(-4.0) }).await.unwrap();
        assert_eq!(rig.fake.last("Input.dispatchMouseEvent"), json!({ "type": "mouseWheel", "x": 0, "y": 1080, "deltaX": 3, "deltaY": -4 }));
        let checked = rig.fake.count("Runtime.evaluate");
        rig.browsers.input("s1", BrowserInput::Key { r#type: KeyEvent::Up, key: "Tab".to_owned(), code: "Tab".to_owned(), modifiers: Num(0.0) }).await.unwrap();
        assert_eq!(rig.fake.last("Input.dispatchKeyEvent")["windowsVirtualKeyCode"], 9);
        assert_eq!(rig.fake.count("Runtime.evaluate"), checked + 1);
        rig.browsers.input("s1", BrowserInput::Text { text: "é".to_owned() }).await.unwrap();
        assert_eq!(rig.fake.last("Input.insertText"), json!({ "text": "é" }));
        rig.browsers.shutdown().await;
    });
}

#[test]
fn does_what_the_view_asks() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let act = |action| rig.browsers.act("s1", action);
        act(BrowserAction::Navigate { url: "localhost:5173".to_owned() }).await.unwrap();
        assert_eq!(rig.fake.last("Page.navigate"), json!({ "url": "http://localhost:5173" }));
        act(BrowserAction::Navigate { url: "file:///etc/passwd".to_owned() }).await.unwrap();
        assert_eq!(rig.fake.count("Page.navigate"), 1);
        act(BrowserAction::Reload).await.unwrap();
        act(BrowserAction::Back).await.unwrap();
        assert_eq!(rig.fake.last("Page.navigateToHistoryEntry"), json!({ "entryId": 10 }));
        act(BrowserAction::Forward).await.unwrap();
        assert_eq!(rig.fake.last("Page.navigateToHistoryEntry"), json!({ "entryId": 12 }));
        act(BrowserAction::Format { format: BrowserFormat::Mobile }).await.unwrap();
        assert_eq!(rig.fake.last("Emulation.setDeviceMetricsOverride"), json!({ "width": 390, "height": 844, "deviceScaleFactor": 2, "mobile": true }));
        assert_eq!(rig.fake.last("Emulation.setTouchEmulationEnabled"), json!({ "enabled": true, "maxTouchPoints": 5 }));
        assert_eq!(rig.browsers.state("s1").unwrap().format, BrowserFormat::Mobile);
        // a tab the agent opens is the one looked at
        rig.fake.emit("Target.targetCreated", json!({ "targetInfo": { "targetId": "T2", "type": "page", "url": "https://a.test/", "title": "A" } }), None);
        until(|| rig.browsers.state("s1").unwrap().active.as_deref() == Some("T2")).await;
        act(BrowserAction::Tab { id: "T1".to_owned() }).await.unwrap();
        assert_eq!(rig.fake.last("Target.activateTarget"), json!({ "targetId": "T1" }));
        assert_eq!(rig.browsers.state("s1").unwrap().active.as_deref(), Some("T1"));
        let asked = rig.fake.methods().len();
        act(BrowserAction::Tab { id: "other".to_owned() }).await.unwrap();
        act(BrowserAction::CloseTab { id: "other".to_owned() }).await.unwrap();
        assert!(!rig.fake.methods()[asked..].iter().any(|method| method.ends_with("activateTarget") || method.ends_with("closeTarget")));
        act(BrowserAction::CloseTab { id: "T1".to_owned() }).await.unwrap();
        until(|| rig.tabs("s1") == ["T2"]).await;
        // the last page closed, the browser goes
        act(BrowserAction::CloseTab { id: "T2".to_owned() }).await.unwrap();
        until(|| rig.browsers.state("s1").is_none() && rig.running() == 0).await;
        // the format picked is kept for the next one
        act(BrowserAction::Open).await.unwrap();
        assert_eq!(rig.browsers.state("s1").unwrap().format, BrowserFormat::Mobile);
        act(BrowserAction::Stop).await.unwrap();
        assert!(rig.browsers.state("s1").is_none());
        rig.browsers.shutdown().await;
    });
}

#[test]
fn keeps_its_own_helper_tab_out_of_the_view() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let info = |url: &str| json!({ "targetInfo": { "targetId": "H", "type": "page", "url": url, "title": "" } });
        rig.fake.emit("Target.targetCreated", info("about:blank"), None);
        until(|| rig.tabs("s1") == ["T1", "H"]).await;
        rig.fake.emit("Target.targetInfoChanged", info(HELPER_TAB), None);
        until(|| rig.tabs("s1") == ["T1"]).await;
        assert_eq!(rig.browsers.state("s1").unwrap().active.as_deref(), Some("T1"));
        rig.browsers.shutdown().await;
    });
}

#[test]
fn closes_a_browser_nobody_uses() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let viewer = rig.browsers.watch("s1").await.unwrap();
        let minutes = |count: u64| async move {
            tokio::time::pause();
            for _ in 0..count {
                tokio::time::advance(Duration::from_secs(60)).await;
                tokio::task::yield_now().await;
            }
            tokio::time::resume();
        };
        minutes(20).await;
        assert!(rig.browsers.state("s1").is_some(), "watched");
        drop(viewer);
        minutes(9).await;
        assert!(rig.browsers.state("s1").is_some());
        minutes(3).await;
        until(|| rig.browsers.state("s1").is_none() && rig.running() == 0).await;
    });
}

#[test]
fn answers_playwright_with_the_browsers_version_and_socket() {
    run(async {
        let rig = Rig::new().await;
        assert_eq!(rig.browsers.version("s1", 2).await.unwrap()["Browser"], "Fake/1");
        assert!(rig.browsers.state("s1.2").is_some(), "launched for it");
        assert!(rig.browsers.socket("s1", 2).await.unwrap().ends_with("/devtools/browser/fake"));
        rig.browsers.shutdown().await;
    });
}

/// A WebSocket as the HTTP server hands it over, and Playwright's end of it.
async fn pair() -> (WebSocketStream<tokio::io::DuplexStream>, WebSocketStream<tokio::io::DuplexStream>) {
    let (server, client) = tokio::io::duplex(64 * 1024);
    futures_util::join!(WebSocketStream::from_raw_socket(server, Role::Server, None), WebSocketStream::from_raw_socket(client, Role::Client, None))
}

async fn received(playwright: &mut WebSocketStream<tokio::io::DuplexStream>) -> Value {
    let message = tokio::time::timeout(Duration::from_secs(5), playwright.next()).await.expect("nothing came").expect("closed").unwrap();
    serde_json::from_str(message.to_text().unwrap()).unwrap()
}

#[test]
fn relays_playwright_to_chrome_and_shows_its_mouse() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let socket = rig.browsers.socket("s1", 0).await.unwrap();
        let (server, mut playwright) = pair().await;
        rig.browsers.connect(server, &socket, "s1");
        let press = json!({ "id": 5, "method": "Input.dispatchMouseEvent", "params": { "type": "mousePressed", "x": 960, "y": 270 } });
        playwright.send(Message::text(press.to_string())).await.unwrap();
        assert_eq!(received(&mut playwright).await["id"], 5);
        let pointer = rig.browsers.state("s1").unwrap().pointer.unwrap();
        assert_eq!((pointer.x, pointer.y, pointer.clicks), (Num(0.5), Num(0.25), Num(1.0)));
        // connected, it does not idle out
        tokio::time::pause();
        for _ in 0..15 {
            tokio::time::advance(Duration::from_secs(60)).await;
            tokio::task::yield_now().await;
        }
        tokio::time::resume();
        assert!(rig.browsers.state("s1").is_some());
        assert_eq!(rig.fake.open.get(), 2);
        playwright.close(None).await.unwrap();
        until(|| rig.fake.open.get() == 1).await;
        rig.browsers.shutdown().await;
    });
}

#[test]
fn closes_playwright_when_its_browser_goes() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let socket = rig.browsers.socket("s1", 0).await.unwrap();
        let (server, mut playwright) = pair().await;
        rig.browsers.connect(server, &socket, "s1");
        until(|| rig.fake.open.get() == 2).await;
        for peer in rig.fake.peers.borrow().iter() {
            peer.send(Message::Close(None)).unwrap();
        }
        let ended = tokio::time::timeout(Duration::from_secs(5), playwright.next()).await.unwrap();
        assert!(matches!(ended, Some(Ok(Message::Close(_))) | None), "{ended:?}");
        rig.browsers.shutdown().await;
    });
}

struct Refusing;

impl CdpFilter for Refusing {
    fn on_client(&mut self, message: &Json) -> FromClient {
        match message["method"].as_str() {
            Some("Browser.close") => FromClient { client: Some(message.clone()), close: true, ..FromClient::default() },
            Some("Browser.crash") => FromClient { client: Some(crate::base::json::as_json(&json!({ "id": message["id"], "error": "no" })).clone()), ..FromClient::default() },
            _ => {
                let mut changed = message.clone();
                changed.insert("params".to_owned(), json!({ "seen": true }));
                FromClient { upstream: Some(Forward::Instead(changed)), ..FromClient::default() }
            }
        }
    }

    fn on_upstream(&mut self, _message: &Json) -> FromUpstream {
        FromUpstream { client: Some(Forward::AsIs), upstream: vec![crate::base::json::as_json(&json!({ "id": 99, "method": "Own.call" })).clone()] }
    }
}

#[test]
fn filters_each_message_of_a_relay() {
    run(async {
        let rig = Rig::new().await;
        let socket = rig.browsers.socket("s1", 0).await.unwrap();
        let (server, mut playwright) = pair().await;
        let commands = Rc::new(RefCell::new(Vec::new()));
        let seen = commands.clone();
        spawn_local(async move { relay(server, &socket, Some(Box::new(Refusing)), move |command| seen.borrow_mut().push(command["method"].clone())).await });
        let say = |id: u32, method: &str| Message::text(json!({ "id": id, "method": method }).to_string());
        playwright.send(say(1, "Browser.crash")).await.unwrap();
        assert_eq!(received(&mut playwright).await, json!({ "id": 1, "error": "no" }));
        playwright.send(say(2, "Page.reload")).await.unwrap();
        assert_eq!(received(&mut playwright).await["id"], 2);
        assert_eq!(rig.fake.last("Page.reload"), json!({ "seen": true }));
        until(|| rig.fake.count("Own.call") > 0).await;
        assert_eq!(rig.fake.count("Browser.crash"), 0);
        assert_eq!(*commands.borrow(), [json!("Page.reload")]);
        playwright.send(say(3, "Browser.close")).await.unwrap();
        while let Some(Ok(message)) = tokio::time::timeout(Duration::from_secs(5), playwright.next()).await.expect("never closed") {
            if message.is_close() {
                break;
            }
        }
        rig.browsers.shutdown().await;
    });
}

/// What browser/shared plugs in, as little of it as shows the plug.
#[derive(Default)]
struct Shared {
    browsers: RefCell<std::rc::Weak<Browsers>>,
    chrome: RefCell<Option<Rc<Chrome>>>,
    released: RefCell<Vec<String>>,
    stopped: Cell<bool>,
}

impl SharedHalf for Rc<Shared> {
    fn open(&self, id: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let (shared, id) = (self.clone(), id.to_owned());
        async move {
            let browsers = shared.browsers.borrow().upgrade().unwrap();
            let chrome = browsers.launch_chrome("_shared").await?;
            shared.chrome.replace(Some(chrome.clone()));
            browsers.add_view(&id, chrome, Vec::new());
            Ok(())
        }
        .boxed_local()
    }
    fn blank(&self, session_id: &str) -> String {
        format!("about:blank#{session_id}")
    }
    fn release(&self, owner: &str) -> LocalBoxFuture<'static, ()> {
        self.released.borrow_mut().push(owner.to_owned());
        std::future::ready(()).boxed_local()
    }
    fn close_idle(&self) {}
    fn shutdown(&self) -> LocalBoxFuture<'static, ()> {
        self.stopped.set(true);
        self.chrome.take().map_or_else(|| std::future::ready(()).boxed_local(), |chrome| chrome.stop().boxed_local())
    }
}

#[test]
fn leaves_the_shared_browser_to_its_own_half() {
    run(async {
        let rig = Rig::new().await;
        let view = format!("s1.{SHARED_LANE}");
        assert_eq!(rig.browsers.ensure(&view).await.map(drop).unwrap_err(), "no such browser");
        let shared = Rc::new(Shared::default());
        shared.browsers.replace(Rc::downgrade(&rig.browsers));
        rig.browsers.set_shared(Rc::new(shared.clone()));
        rig.browsers.act(&view, BrowserAction::Navigate { url: "a.test".to_owned() }).await.unwrap();
        // a tab of the shared browser is created empty, to be known as the session's, then sent to the address
        assert_eq!(rig.fake.last("Target.createTarget"), json!({ "url": "about:blank#s1", "newWindow": true }));
        assert_eq!(rig.fake.last("Page.navigate"), json!({ "url": "https://a.test" }));
        assert_eq!(rig.fake.count("Target.detachFromTarget"), 1);
        rig.browsers.stop(&view).await;
        assert_eq!(rig.running(), 1, "a view's stop leaves the Chrome of every session");
        rig.browsers.ensure("s1.2").await.unwrap();
        rig.browsers.stop("s1.2").await;
        assert_eq!(*shared.released.borrow(), ["s1.2"]);
        rig.browsers.stop_session("s1").await;
        assert_eq!(shared.released.borrow()[1..], ["s1", "s1.1", "s1.2", "s1.3", "s1.4"]);
        rig.browsers.shutdown().await;
        assert!(shared.stopped.get());
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn frees_a_profile_a_chrome_left_behind_still_holds() {
    run(async {
        let rig = Rig::new().await;
        let profile = rig.folder.path().join("browsers/s1");
        std::fs::create_dir_all(&profile).unwrap();
        let mut left = tokio::process::Command::new("sh").args(["-c", "sleep 30; :", "sh", &format!("--user-data-dir={}", profile.display())]).spawn().unwrap();
        std::os::unix::fs::symlink(format!("host-{}", left.id().unwrap()), profile.join("SingletonLock")).unwrap();
        let ended = spawn_local(async move { left.wait().await.unwrap() });
        rig.browsers.ensure("s1").await.unwrap();
        assert!(!tokio::time::timeout(Duration::from_secs(5), ended).await.expect("the old one still runs").unwrap().success());
        assert!(profile.join("SingletonLock").symlink_metadata().is_err());
        rig.browsers.shutdown().await;
    });
}

#[test]
fn answers_a_call_made_after_the_connection_ended() {
    run(async {
        let rig = Rig::new().await;
        let port = std::fs::read_to_string(rig.folder.path().join("port")).unwrap();
        let cdp = Cdp::connect(&format!("ws://127.0.0.1:{}/devtools/browser/fake", port.lines().next().unwrap()), Duration::from_secs(5)).await.unwrap();
        let ended = Rc::new(Cell::new(false));
        let told = ended.clone();
        cdp.on_close(move || told.set(true));
        until(|| rig.fake.peers.borrow().len() == 1).await;
        rig.fake.peers.borrow()[0].send(Message::Close(None)).unwrap();
        until(|| ended.get()).await;
        let answered = tokio::time::timeout(Duration::from_secs(2), cdp.send("Page.reload", json!({}), None)).await.expect("never answered");
        assert_eq!(answered.map(drop).unwrap_err(), "browser closed");
    });
}

#[test]
fn finishes_what_was_asked_when_the_one_who_asked_leaves() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        rig.browsers.ensure("s1.1").await.unwrap();
        // asked, then not waited for: a page or a request that goes away
        assert!(futures_util::poll!(std::pin::pin!(rig.browsers.act("s1", BrowserAction::Format { format: BrowserFormat::Mobile }))).is_pending());
        let touched = json!({ "enabled": true, "maxTouchPoints": 5 });
        until(|| rig.fake.calls.borrow().iter().any(|call| call.0 == "Emulation.setTouchEmulationEnabled" && call.1 == touched)).await;
        assert!(futures_util::poll!(std::pin::pin!(rig.browsers.forget("s1"))).is_pending());
        until(|| rig.running() == 0 && !rig.folder.path().join("browsers/s1").exists()).await;
        rig.browsers.shutdown().await;
    });
}

#[test]
fn an_address_asked_as_the_view_opens_goes_to_the_one_tab_there_is() {
    run(async {
        let rig = Rig::new().await;
        let (gone, viewer) = tokio::join!(rig.browsers.act("s1", BrowserAction::Navigate { url: "localhost:5173".to_owned() }), rig.browsers.watch("s1"));
        gone.unwrap();
        let _viewer = viewer.unwrap();
        until(|| rig.fake.count("Page.navigate") == 1).await;
        assert_eq!((rig.fake.count("Target.createTarget"), rig.tabs("s1")), (0, vec!["T1".to_owned()]));
        rig.browsers.shutdown().await;
    });
}

#[test]
fn a_picked_element_is_pictured_with_the_view_left_as_it_was() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let _viewer = rig.browsers.watch("s1").await.unwrap();
        until(|| rig.fake.count("Page.startScreencast") == 1).await;
        let mut page = Vec::new();
        jpeg_encoder::Encoder::new(&mut page, 90).encode(&vec![200; 1000 * 500 * 3], 1000, 500, jpeg_encoder::ColorType::Rgb).unwrap();
        rig.frame(&page, 1000, 500);
        until(|| rig.browsers.state("s1").is_some_and(|state| state.size.is_some())).await;
        let hovered = rig.browsers.point("s1", 0.2, 0.2, None).await.unwrap().unwrap();
        assert_eq!((hovered.label.as_str(), hovered.text, hovered.picture), ("button#pay", None, None));
        assert_eq!(rig.fake.last("Page.createIsolatedWorld"), json!({ "frameId": "F1", "worldName": "snowkite" }));
        assert!(rig.fake.last("Runtime.evaluate")["expression"].as_str().unwrap().ends_with("(200, 100, false)"));
        let picked = rig.browsers.point("s1", 0.2, 0.2, Some("Data of a page.")).await.unwrap().unwrap();
        assert!(picked.text.unwrap().starts_with("Data of a page.") && STANDARD.decode(picked.picture.unwrap()).unwrap().starts_with(&[0xff, 0xd8]));
        let cast: Vec<String> = rig.fake.methods().into_iter().filter(|method| method.ends_with("Screencast") || method.ends_with("Screenshot")).collect();
        assert_eq!(cast, ["Page.startScreencast"], "Chrome takes no other picture: the view would show it");
        rig.browsers.shutdown().await;
    });
}

fn key(kind: KeyEvent, key: &str, code: &str, modifiers: u32) -> BrowserInput {
    BrowserInput::Key { r#type: kind, key: key.to_owned(), code: code.to_owned(), modifiers: Num(modifiers.into()) }
}

const META: u32 = 4;

impl Rig {
    /// A zoom shortcut pressed and released over the picture of `id`.
    async fn zoom(&self, id: &str, character: &str, code: &str) {
        self.browsers.input(id, key(KeyEvent::Down, character, code, META)).await.unwrap();
        self.browsers.input(id, key(KeyEvent::Up, character, code, META)).await.unwrap();
    }

    /// The last layout asked for: width, height, scale factor.
    fn metrics(&self) -> (Value, Value, Value) {
        let metrics = self.fake.last("Emulation.setDeviceMetricsOverride");
        (metrics["width"].clone(), metrics["height"].clone(), metrics["deviceScaleFactor"].clone())
    }

    fn size(&self, id: &str) -> Option<(f64, f64)> {
        self.browsers.state(id).unwrap().size.map(|size| (size.width.0, size.height.0))
    }
}

#[test]
fn zooms_the_page_on_the_zoom_shortcuts() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        rig.zoom("s1", "=", "Equal").await;
        assert_eq!(rig.metrics(), (json!(1745), json!(982), json!(1.1)));
        assert_eq!(rig.fake.count("Input.dispatchKeyEvent"), 0, "neither the press nor the release reaches the page");
        rig.zoom("s1", "0", "Digit0").await;
        assert_eq!(rig.metrics(), (json!(1920), json!(1080), json!(1)));
        let asked = rig.fake.count("Emulation.setDeviceMetricsOverride");
        rig.zoom("s1", "0", "Digit0").await;
        assert_eq!(rig.fake.count("Emulation.setDeviceMetricsOverride"), asked, "nothing changes, nothing is sent");
        // the command key released before the other one
        rig.browsers.input("s1", key(KeyEvent::Down, "-", "Minus", META)).await.unwrap();
        rig.browsers.input("s1", key(KeyEvent::Up, "-", "Minus", 0)).await.unwrap();
        assert_eq!(rig.fake.count("Input.dispatchKeyEvent"), 0);
        // without it the same keys are typed
        rig.browsers.input("s1", key(KeyEvent::Down, "0", "Digit0", 0)).await.unwrap();
        rig.browsers.input("s1", key(KeyEvent::Up, "0", "Digit0", 0)).await.unwrap();
        rig.browsers.input("s1", key(KeyEvent::Up, "-", "Minus", 0)).await.unwrap();
        assert_eq!(rig.fake.count("Input.dispatchKeyEvent"), 3);
        rig.browsers.shutdown().await;
    });
}

#[test]
fn stops_zooming_at_both_ends() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let ends = [("+", "Equal", (json!(640), json!(360), json!(3))), ("-", "Minus", (json!(3840), json!(2160), json!(0.5)))];
        for (character, code, end) in ends {
            for _ in 0..20 {
                rig.zoom("s1", character, code).await;
            }
            assert_eq!(rig.metrics(), end);
            let asked = rig.fake.count("Emulation.setDeviceMetricsOverride");
            rig.zoom("s1", character, code).await;
            assert_eq!(rig.fake.count("Emulation.setDeviceMetricsOverride"), asked);
        }
        rig.browsers.shutdown().await;
    });
}

#[test]
fn keeps_the_size_and_the_clicks_right_while_zoomed() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let _viewer = rig.browsers.watch("s1").await.unwrap();
        rig.frame(b"one", 1920, 1080);
        until(|| rig.size("s1") == Some((1920.0, 1080.0))).await;
        for _ in 0..7 {
            rig.zoom("s1", "=", "Equal").await;
        }
        assert_eq!(rig.size("s1"), Some((1920.0, 1080.0)), "the picture of before is still the one shown");
        rig.frame(b"two", 640, 360);
        until(|| rig.fake.count("Page.screencastFrameAck") == 2).await;
        assert_eq!(rig.size("s1"), Some((1920.0, 1080.0)));
        rig.browsers.input("s1", mouse(MouseEvent::Pressed, 0.5, 0.5)).await.unwrap();
        let click = rig.fake.last("Input.dispatchMouseEvent");
        assert_eq!((&click["x"], &click["y"]), (&json!(320), &json!(180)));
        rig.browsers.shutdown().await;
    });
}

#[test]
fn keeps_a_mobile_page_mobile_when_zoomed() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        rig.browsers.act("s1", BrowserAction::Format { format: BrowserFormat::Mobile }).await.unwrap();
        let _viewer = rig.browsers.watch("s1").await.unwrap();
        rig.frame(b"one", 390, 844);
        until(|| rig.size("s1") == Some((390.0, 844.0))).await;
        // held down, faster than the pictures come
        for _ in 0..12 {
            rig.zoom("s1", "=", "Equal").await;
        }
        assert_eq!(rig.metrics(), (json!(130), json!(281), json!(6)));
        assert_eq!(rig.browsers.state("s1").unwrap().format, BrowserFormat::Mobile);
        rig.browsers.shutdown().await;
    });
}

#[test]
fn zooms_a_page_the_agent_made_phone_wide_as_a_phone() {
    run(async {
        let rig = Rig::new().await;
        rig.followed("s1").await;
        let _viewer = rig.browsers.watch("s1").await.unwrap();
        rig.frame(b"one", 400, 800);
        until(|| rig.size("s1") == Some((400.0, 800.0))).await;
        rig.zoom("s1", "=", "Equal").await;
        assert_eq!(rig.browsers.state("s1").unwrap().format, BrowserFormat::Mobile);
        assert_eq!(rig.metrics(), (json!(355), json!(767), json!(2.2)));
        rig.browsers.shutdown().await;
    });
}

#[test]
fn zooms_the_shared_browser_too_and_keeps_the_zoom_across_tabs() {
    run(async {
        let rig = Rig::new().await;
        let view = format!("s1.{SHARED_LANE}");
        let shared = Rc::new(Shared::default());
        shared.browsers.replace(Rc::downgrade(&rig.browsers));
        rig.browsers.set_shared(Rc::new(shared.clone()));
        let _viewer = rig.browsers.watch(&view).await.unwrap();
        // the shared half hands the view its events
        let opened = |id: &str| {
            let params = json!({ "targetInfo": { "targetId": id, "type": "page", "url": "https://a.test/", "title": "A" } });
            rig.browsers.view_event(&view, "Target.targetCreated", &crate::base::json::as_json(&params).clone(), None);
        };
        opened("T1");
        until(|| rig.fake.count("Emulation.setTouchEmulationEnabled") > 0).await;
        rig.zoom(&view, "+", "NumpadAdd").await;
        assert_eq!(rig.metrics(), (json!(1745), json!(982), json!(1.1)));
        let asked = rig.fake.count("Emulation.setDeviceMetricsOverride");
        opened("T2");
        until(|| rig.fake.count("Emulation.setDeviceMetricsOverride") > asked).await;
        assert_eq!(rig.metrics(), (json!(1745), json!(982), json!(1.1)));
        rig.browsers.shutdown().await;
    });
}
