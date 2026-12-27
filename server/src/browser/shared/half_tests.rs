//! The shared half against a fake Chrome: a real process (session/fake-chrome.sh) and a DevTools endpoint here.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use shared::accounts::browser::SHARED_LANE;
use shared::types::{BrowserAction, Secret};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::{LocalSet, spawn_local};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::*;
use crate::browser::session::{Browsers, HELPER_TAB, IDLE, Options, SharedHalf};
use crate::keys::secrets::{Cookie, Login, TypeInput};

/// What Snowkite asked Chrome: the method, its parameters, the session.
type Call = (String, Value, Option<String>);
type Peer = mpsc::UnboundedSender<Message>;

#[derive(Clone, Default)]
struct Fake {
    calls: Rc<RefCell<Vec<Call>>>,
    /// one per connection, the first Snowkite's own
    peers: Rc<RefCell<Vec<Peer>>>,
    open: Rc<Cell<usize>>,
    targets: Rc<Cell<u32>>,
    cookies: Rc<RefCell<Value>>,
    /// what Runtime.evaluate says has focus
    focused: Rc<RefCell<Value>>,
    /// the origin asking for a password when a page is opened
    asks: Rc<RefCell<Option<String>>>,
    /// the methods never answered
    mute: Rc<RefCell<Vec<&'static str>>>,
}

fn say(peer: &Peer, message: Value) {
    let _ = peer.send(Message::text(message.to_string()));
}

impl Fake {
    /// An event, on Snowkite's own connection.
    fn emit(&self, method: &str, params: Value) {
        say(&self.peers.borrow()[0], json!({ "method": method, "params": params }));
    }

    fn count(&self, method: &str) -> usize {
        self.calls.borrow().iter().filter(|call| call.0 == method).count()
    }

    fn all(&self, method: &str) -> Vec<Value> {
        self.calls.borrow().iter().filter(|call| call.0 == method).map(|call| call.1.clone()).collect()
    }

    fn last(&self, method: &str) -> Value {
        self.all(method).pop().unwrap_or_else(|| panic!("{method} was not asked"))
    }

    fn told(&self, kind: &str, target: &str, url: &str) {
        self.emit(kind, json!({ "targetInfo": { "targetId": target, "type": "page", "url": url, "title": "" } }));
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

    fn command(&self, command: &Value, out: &Peer) {
        let method = command["method"].as_str().unwrap().to_owned();
        let params = command["params"].clone();
        let session = command["sessionId"].as_str().map(str::to_owned);
        self.calls.borrow_mut().push((method.clone(), params.clone(), session.clone()));
        if self.mute.borrow().contains(&method.as_str()) {
            return;
        }
        let event = |method: &str, params: Value| say(out, json!({ "method": method, "params": params, "sessionId": session }));
        let target = |kind: &str, id: &str, url: &str| say(out, json!({ "method": kind, "params": { "targetInfo": { "targetId": id, "type": "page", "url": url, "title": "" } } }));
        let result = match method.as_str() {
            "Target.setDiscoverTargets" => {
                target("Target.targetCreated", "T1", "about:blank");
                json!({})
            }
            "Target.createTarget" => {
                self.targets.set(self.targets.get() + 1);
                let id = format!("N{}", self.targets.get());
                target("Target.targetCreated", &id, params["url"].as_str().unwrap());
                json!({ "targetId": id })
            }
            "Target.attachToTarget" => json!({ "sessionId": format!("S-{}", params["targetId"].as_str().unwrap()) }),
            "Target.closeTarget" => {
                say(out, json!({ "method": "Target.targetDestroyed", "params": { "targetId": params["targetId"] } }));
                json!({})
            }
            "Storage.getCookies" => json!({ "cookies": *self.cookies.borrow() }),
            "Runtime.evaluate" => json!({ "result": { "value": *self.focused.borrow() } }),
            "Page.navigate" => {
                if let Some(origin) = self.asks.borrow().clone() {
                    let frame = format!("N{}", self.targets.get());
                    event("Fetch.authRequired", json!({ "requestId": "r1", "authChallenge": { "source": "Server", "origin": origin } }));
                    event("Network.responseReceived", json!({ "type": "Document", "frameId": frame, "response": { "status": 200 } }));
                    event("Page.loadEventFired", json!({}));
                } else {
                    event("Page.loadEventFired", json!({}));
                }
                json!({})
            }
            _ => json!({}),
        };
        let mut answer = json!({ "id": command["id"], "result": result });
        if let Some(session) = session {
            answer["sessionId"] = session.into();
        }
        say(out, answer);
    }
}

struct Rig {
    folder: tempfile::TempDir,
    fake: Fake,
    browsers: Rc<Browsers>,
    shared: Rc<SharedBrowser>,
    logged: Rc<RefCell<Vec<String>>>,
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
        let profiles = folder.path().join("browsers");
        let browsers = Browsers::new(Options { chrome: Some(chrome), folder: profiles.clone(), on_state: Box::new(|_, _| {}), log: Box::new(|_, _| {}) });
        let logged: Rc<RefCell<Vec<String>>> = Rc::default();
        let seen = logged.clone();
        let shared = SharedBrowser::plug(&browsers, profiles, || vec!["kept.example".to_owned()], move |what, why| seen.borrow_mut().push(format!("{what}: {why}")));
        Self { folder, fake, browsers, shared, logged }
    }

    fn pids(&self) -> Vec<i32> {
        std::fs::read_to_string(self.folder.path().join("pids")).unwrap_or_default().lines().map(|line| line.parse().unwrap()).collect()
    }

    /// The Chromes launched and still there.
    fn running(&self) -> usize {
        // SAFETY: signal 0 only asks whether the process is there
        self.pids().into_iter().filter(|pid| unsafe { libc::kill(*pid, 0) } == 0).count()
    }

    fn tabs(&self, id: &str) -> Vec<String> {
        self.browsers.state(id).map(|state| state.tabs.into_iter().map(|tab| tab.id).collect()).unwrap_or_default()
    }

    fn sites_file(&self) -> PathBuf {
        self.folder.path().join("browsers/_shared").join(SITES_FILE)
    }

    fn sites(&self) -> Vec<String> {
        read_sites(&self.sites_file())
    }

    /// A tab `target` of `session`'s in the shared Chrome, as its Playwright would open it, sent to `url`.
    async fn tab(&self, session: &str, target: &str, url: &str) {
        self.shared.socket().await.unwrap();
        let blank = SharedHalf::blank(&self.shared, session);
        self.fake.told("Target.targetCreated", target, &blank);
        self.fake.told("Target.targetInfoChanged", target, url);
        let view = view_of(session);
        until(|| self.browsers.state(&view).is_some_and(|state| state.tabs.iter().any(|tab| tab.id == target && tab.url == url))).await;
    }
}

fn view_of(session: &str) -> String {
    format!("{session}.{SHARED_LANE}")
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

async fn minutes(count: u64) {
    tokio::time::pause();
    for _ in 0..count {
        tokio::time::advance(Duration::from_secs(60)).await;
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    }
    tokio::time::resume();
}

fn cookie(domain: &str) -> Value {
    json!({ "name": "n", "value": "v", "domain": domain, "path": "/", "secure": true, "httpOnly": true, "sameSite": "Lax", "session": false })
}

#[test]
fn launches_one_chrome_and_clears_what_was_left_before_anyone_uses_it() {
    run(async {
        let rig = Rig::new().await;
        std::fs::create_dir_all(rig.sites_file().parent().unwrap()).unwrap();
        write_sites(&rig.sites_file(), &["https://left.example".to_owned(), "https://sso.kept.example".to_owned()]).unwrap();
        rig.fake.cookies.replace(json!([cookie(".left.example"), cookie(".google.com"), cookie("app.kept.example")]));
        let (first, second) = futures_util::join!(rig.shared.socket(), rig.shared.socket());
        assert_eq!(first.unwrap(), second.unwrap());
        assert_eq!(rig.pids().len(), 1);
        let launched = std::fs::read_to_string(rig.folder.path().join("launches")).unwrap();
        assert!(launched.contains("--disable-backgrounding-occluded-windows") && launched.contains("_shared"), "{launched}");
        assert_eq!(rig.fake.last("Browser.setDownloadBehavior"), json!({ "behavior": "deny" }));
        assert_eq!(
            rig.fake.all("Storage.setCookies"),
            [json!({ "cookies": [{ "name": "n", "value": "", "domain": ".left.example", "path": "/", "secure": true, "httpOnly": true, "expires": 1, "sameSite": "Lax" }] })]
        );
        // a site kept since it was visited keeps its data
        assert_eq!(rig.fake.all("Storage.clearDataForOrigin"), [json!({ "origin": "https://left.example", "storageTypes": "all" })]);
        assert_eq!(rig.fake.count("Target.closeTarget"), 1, "the tab it cleared through");
        assert_eq!(rig.sites(), Vec::<String>::new());
        assert_eq!(rig.shared.version().await.unwrap()["Browser"], "Fake/1");
        rig.browsers.shutdown().await;
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn keeps_the_sites_it_could_not_clear_for_the_next_launch() {
    run(async {
        let rig = Rig::new().await;
        std::fs::create_dir_all(rig.sites_file().parent().unwrap()).unwrap();
        write_sites(&rig.sites_file(), &["https://left.example".to_owned()]).unwrap();
        rig.fake.mute.borrow_mut().push("Storage.getCookies");
        let shared = rig.shared.clone();
        let asked = spawn_local(async move { shared.socket().await });
        until(|| rig.fake.count("Storage.getCookies") == 1).await;
        // Snowkite stops while the Chrome does not answer
        rig.browsers.shutdown().await;
        assert!(asked.await.unwrap().is_err());
        assert_eq!(rig.sites(), ["https://left.example"]);
        assert_eq!(rig.running(), 0);
    });
}

#[test]
fn leaves_no_chrome_when_stopped_while_it_starts() {
    run(async {
        let rig = Rig::new().await;
        std::fs::write(rig.folder.path().join("hold"), "").unwrap();
        let shared = rig.shared.clone();
        let asked = spawn_local(async move { shared.socket().await });
        until(|| rig.running() == 1).await;
        rig.browsers.shutdown().await;
        assert!(asked.await.unwrap().is_err());
        assert_eq!(rig.running(), 0);
        assert!(rig.shared.socket().await.is_err(), "nothing is launched any more");
    });
}

#[test]
fn shows_each_session_its_own_tabs_only_and_drives_no_other() {
    run(async {
        let rig = Rig::new().await;
        rig.tab("s1", "a", "https://one.example/").await;
        rig.tab("s2", "b", "https://two.example/").await;
        assert_eq!(rig.tabs(&view_of("s1")), ["a"]);
        assert_eq!(rig.tabs(&view_of("s2")), ["b"]);
        // a tab nobody created is in no view
        rig.fake.told("Target.targetCreated", "stray", "https://three.example/");
        rig.fake.told("Target.targetCreated", "helper", HELPER_TAB);
        rig.tab("s1", "c", "https://one.example/next").await;
        assert_eq!(rig.tabs(&view_of("s1")), ["a", "c"]);
        let closed = rig.fake.count("Target.closeTarget");
        rig.browsers.act(&view_of("s1"), BrowserAction::CloseTab { id: "b".to_owned() }).await.unwrap();
        rig.browsers.act(&view_of("s1"), BrowserAction::Tab { id: "b".to_owned() }).await.unwrap();
        assert_eq!(rig.fake.count("Target.closeTarget"), closed);
        assert_eq!(rig.fake.count("Target.activateTarget"), 0);
        assert_eq!(rig.sites(), ["https://one.example", "https://two.example"]);
        // a view stopped and asked for again holds the session's tabs still open
        rig.browsers.stop(&view_of("s1")).await;
        rig.browsers.ensure(&view_of("s1")).await.unwrap();
        assert_eq!(rig.tabs(&view_of("s1")), ["a", "c"]);
        rig.fake.emit("Target.targetDestroyed", json!({ "targetId": "c" }));
        until(|| rig.tabs(&view_of("s1")) == ["a"]).await;
        rig.browsers.shutdown().await;
    });
}

#[test]
fn closes_an_owners_tabs_and_clears_its_sites_when_it_goes() {
    run(async {
        let rig = Rig::new().await;
        rig.tab("s1", "a", "https://one.example/").await;
        rig.tab("s2", "b", "https://two.example/").await;
        rig.fake.cookies.replace(json!([cookie(".one.example"), cookie(".two.example"), cookie(".google.com")]));
        let cleared = rig.fake.count("Storage.setCookies");
        rig.browsers.stop_session("s1").await;
        assert!(rig.fake.all("Target.closeTarget").contains(&json!({ "targetId": "a" })));
        assert!(!rig.fake.all("Target.closeTarget").contains(&json!({ "targetId": "b" })));
        assert_eq!(rig.fake.count("Storage.setCookies"), cleared + 1);
        assert_eq!(rig.fake.last("Storage.setCookies")["cookies"].as_array().unwrap().len(), 1);
        assert_eq!(rig.fake.last("Storage.setCookies")["cookies"][0]["domain"], ".one.example");
        assert_eq!(rig.fake.last("Storage.clearDataForOrigin"), json!({ "origin": "https://one.example", "storageTypes": "all" }));
        assert_eq!(rig.tabs(&view_of("s2")), ["b"]);
        rig.browsers.shutdown().await;
    });
}

#[test]
fn stops_the_shared_chrome_nobody_watches_nor_is_connected_to() {
    run(async {
        let rig = Rig::new().await;
        rig.tab("s1", "a", "https://one.example/").await;
        let viewer = rig.browsers.watch(&view_of("s1")).await.unwrap();
        minutes(IDLE.as_secs() / 60 + 3).await;
        assert_eq!(rig.running(), 1, "watched");
        drop(viewer);
        let (server, mut playwright) = pair().await;
        let socket = rig.shared.socket().await.unwrap();
        rig.shared.connect(server, &socket, "s1");
        until(|| rig.fake.open.get() == 2).await;
        minutes(IDLE.as_secs() / 60 + 3).await;
        assert_eq!(rig.running(), 1, "connected");
        playwright.close(None).await.unwrap();
        until(|| rig.fake.open.get() == 1).await;
        minutes(IDLE.as_secs() / 60 + 3).await;
        until(|| rig.running() == 0).await;
        assert!(rig.browsers.states().is_empty());
        // its profile stays, and the next one launched clears what was left there
        assert_eq!(rig.sites(), ["https://one.example"]);
        rig.shared.socket().await.unwrap();
        assert_eq!(rig.pids().len(), 2);
        assert_eq!(rig.sites(), Vec::<String>::new());
        rig.browsers.shutdown().await;
    });
}

#[test]
fn forgets_the_shared_chrome_that_died_and_launches_another() {
    run(async {
        let rig = Rig::new().await;
        rig.tab("s1", "a", "https://one.example/").await;
        // SAFETY: a pid of a child of this test
        unsafe { libc::kill(rig.pids()[0], libc::SIGKILL) };
        until(|| rig.browsers.states().is_empty()).await;
        rig.shared.socket().await.unwrap();
        assert_eq!(rig.pids().len(), 2);
        rig.browsers.shutdown().await;
    });
}

async fn pair() -> (WebSocketStream<tokio::io::DuplexStream>, WebSocketStream<tokio::io::DuplexStream>) {
    let (server, client) = tokio::io::duplex(64 * 1024);
    futures_util::join!(WebSocketStream::from_raw_socket(server, Role::Server, None), WebSocketStream::from_raw_socket(client, Role::Client, None))
}

async fn received(playwright: &mut WebSocketStream<tokio::io::DuplexStream>) -> Option<Value> {
    let message = tokio::time::timeout(Duration::from_secs(5), playwright.next()).await.expect("nothing came")?.ok()?;
    message.is_text().then(|| serde_json::from_str(message.to_text().unwrap()).unwrap())
}

/// relays an owned tab
#[test]
fn relays_an_owned_tab() {
    run(async {
        let rig = Rig::new().await;
        let socket = rig.shared.socket().await.unwrap();
        let (server, mut playwright) = pair().await;
        rig.shared.connect(server, &socket, "s1");
        let create = json!({ "id": 1, "method": "Target.createTarget", "params": { "url": "about:blank" } });
        playwright.send(Message::text(create.to_string())).await.unwrap();
        let event = received(&mut playwright).await.unwrap();
        assert!(event["params"]["targetInfo"]["url"].as_str().unwrap().contains("#os-"), "{event}");
        assert_eq!(received(&mut playwright).await.unwrap(), json!({ "id": 1, "result": { "targetId": "N1" } }));
        rig.browsers.shutdown().await;
    });
}

/// closes the client when Chrome goes
#[test]
fn closes_the_client_when_chrome_goes() {
    run(async {
        let rig = Rig::new().await;
        let socket = rig.shared.socket().await.unwrap();
        let (server, mut playwright) = pair().await;
        rig.shared.connect(server, &socket, "s1");
        until(|| rig.fake.open.get() == 2).await;
        rig.fake.peers.borrow()[1].send(Message::Close(None)).unwrap();
        assert_eq!(received(&mut playwright).await, None);
        rig.browsers.shutdown().await;
    });
}

/// relays nothing for a client gone while the shared Chrome started
#[test]
fn relays_nothing_for_a_client_gone_while_the_shared_chrome_started() {
    run(async {
        let rig = Rig::new().await;
        let socket = rig.shared.socket().await.unwrap();
        let (server, mut playwright) = pair().await;
        playwright.close(None).await.unwrap();
        drop(playwright);
        rig.shared.connect(server, &socket, "s1");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(rig.fake.open.get(), 1, "no connection to Chrome left open");
        // nor does it keep the Chrome from idling out
        minutes(IDLE.as_secs() / 60 + 3).await;
        until(|| rig.running() == 0).await;
        rig.browsers.shutdown().await;
    });
}

#[test]
fn sets_a_cookie_but_never_on_a_kept_site_of_the_shared_browser() {
    run(async {
        let rig = Rig::new().await;
        let cookie = |url: &str| Cookie { name: "sid".to_owned(), value: Secret::from("made-up-value".to_owned()), url: url.to_owned() };
        for url in ["https://accounts.google.com/", "https://sso.kept.example/"] {
            assert_eq!(rig.shared.set_cookie("s1", cookie(url), true).await.unwrap_err(), "that site holds your own accounts in the shared browser");
        }
        assert_eq!(rig.pids().len(), 0, "refused before anything is launched");
        rig.shared.set_cookie("s1", cookie("https://app.example/"), true).await.unwrap();
        assert_eq!(rig.fake.last("Storage.setCookies"), json!({ "cookies": [{ "name": "sid", "value": "made-up-value", "url": "https://app.example/" }] }));
        assert_eq!(rig.sites(), ["https://app.example"]);
        // in its own browser, any site
        rig.shared.set_cookie("s1", cookie("https://accounts.google.com/"), false).await.unwrap();
        assert_eq!(rig.pids().len(), 2);
        assert_eq!(rig.sites(), ["https://app.example"]);
        rig.browsers.shutdown().await;
    });
}

fn typed(url: &str, shared: bool, any_field: bool) -> TypeInput {
    TypeInput { value: Secret::from("made-up-password".to_owned()), url: url.to_owned(), shared, any_field }
}

#[test]
fn types_a_key_only_into_a_field_of_the_sessions_own_tab() {
    run(async {
        let rig = Rig::new().await;
        let refused = |input| {
            let shared = rig.shared.clone();
            async move { shared.type_value("s1", input).await.unwrap_err() }
        };
        assert_eq!(refused(typed("", false, false)).await, "your browser is not open");
        assert_eq!(refused(typed("", true, false)).await, "your shared browser is not open");
        rig.tab("s2", "b", "https://site.example/login").await;
        assert_eq!(refused(typed("", true, false)).await, "no tab of yours is open");
        assert_eq!(refused(typed("https://site.example/", true, false)).await, "no tab of yours is on https://site.example/");
        rig.tab("s1", "a", "https://site.example/login?token=x").await;
        rig.fake.focused.replace(json!("password"));
        assert_eq!(rig.shared.type_value("s1", typed("https://site.example/", true, false)).await.unwrap(), "https://site.example/login");
        assert_eq!(rig.fake.last("Target.attachToTarget"), json!({ "targetId": "a", "flatten": true }));
        assert_eq!(rig.fake.last("Input.insertText"), json!({ "text": "made-up-password" }));
        rig.tab("s1", "c", "https://other.example/").await;
        assert_eq!(refused(typed("", true, false)).await, "several tabs: give the address of the one to type in (https://site/…)");
        for (focused, why) in [
            (json!("frame"), "the field that has focus in https://site.example/login is in a frame of another site"),
            (json!(false), "no field to type in has focus in https://site.example/login: click in it first"),
            (json!("text"), "the field that has focus in https://site.example/login is not a password field: add --any-field to type the key into it (the page may show it back)"),
        ] {
            rig.fake.focused.replace(focused);
            assert_eq!(refused(typed("https://site.example/", true, false)).await, why);
        }
        assert_eq!(rig.fake.count("Input.insertText"), 1);
        rig.shared.type_value("s1", typed("https://site.example/", true, true)).await.unwrap();
        assert_eq!(rig.fake.count("Input.insertText"), 2);
        // a browser that does not answer: said, and nothing is typed later
        rig.fake.mute.borrow_mut().push("Runtime.evaluate");
        let shared = rig.shared.clone();
        let asked = spawn_local(async move { shared.type_value("s1", typed("https://site.example/", true, true)).await });
        until(|| rig.fake.count("Runtime.evaluate") == 6).await;
        minutes(1).await;
        assert_eq!(asked.await.unwrap().unwrap_err(), "the browser did not answer");
        assert_eq!(rig.fake.count("Input.insertText"), 2);
        rig.browsers.shutdown().await;
    });
}

fn login(url: &str) -> Login {
    Login { url: url.to_owned(), username: Secret::from("qa".to_owned()), password: Secret::from("made-up-password".to_owned()) }
}

#[test]
fn signs_in_only_to_the_sites_own_host_in_the_sessions_own_browser() {
    run(async {
        let rig = Rig::new().await;
        rig.fake.asks.replace(Some("https://staging.example".to_owned()));
        rig.shared.sign_in("s1", login("https://staging.example/")).await.unwrap();
        assert_eq!(rig.fake.last("Target.createTarget"), json!({ "url": HELPER_TAB, "background": true }));
        assert_eq!(rig.fake.last("Emulation.setScriptExecutionDisabled"), json!({ "value": true }));
        assert_eq!(rig.fake.last("Fetch.continueWithAuth")["authChallengeResponse"], json!({ "response": "ProvideCredentials", "username": "qa", "password": "made-up-password" }));
        assert_eq!(rig.fake.count("Target.closeTarget"), 1);
        assert!(std::fs::read_to_string(rig.folder.path().join("launches")).unwrap().contains("browsers/s1 "), "the session's own, never the shared one");
        rig.fake.asks.replace(Some("https://elsewhere.example".to_owned()));
        let why = rig.shared.sign_in("s1", login("https://staging.example/")).await.unwrap_err();
        assert_eq!(why, "https://elsewhere.example asked for the login, not https://staging.example: not given");
        assert_eq!(rig.fake.last("Fetch.continueWithAuth")["authChallengeResponse"], json!({ "response": "CancelAuth" }));
        rig.fake.asks.replace(None);
        let why = rig.shared.sign_in("s1", login("https://staging.example/")).await.unwrap_err();
        assert!(why.starts_with("this page asked for no login"), "{why}");
        assert_eq!(rig.fake.count("Target.closeTarget"), 3);
        // nothing answers: said after twenty seconds, its tab closed
        rig.fake.mute.borrow_mut().push("Page.navigate");
        let shared = rig.shared.clone();
        let asked = spawn_local(async move { shared.sign_in("s1", login("https://staging.example/")).await });
        until(|| rig.fake.count("Page.navigate") == 4).await;
        minutes(1).await;
        assert_eq!(asked.await.unwrap().unwrap_err(), "the site did not answer");
        assert_eq!(rig.fake.count("Target.closeTarget"), 4);
        // whoever asked leaving, the tab is still closed
        let shared = rig.shared.clone();
        let asked = spawn_local(async move { shared.sign_in("s1", login("https://staging.example/")).await });
        until(|| rig.fake.count("Page.navigate") == 5).await;
        asked.abort();
        minutes(1).await;
        until(|| rig.fake.count("Target.closeTarget") == 5).await;
        assert!(rig.logged.borrow().iter().all(|line| !line.contains("made-up-password")), "{:?}", rig.logged.borrow());
        rig.browsers.shutdown().await;
    });
}
