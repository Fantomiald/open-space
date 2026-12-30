//! What sessions, services and agents reach without the page: webhooks, MCP, secrets and the computer's addresses.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use futures_util::future::{FutureExt, LocalBoxFuture};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use shared::types::TriggerRunOutcome;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message;

use super::*;
use crate::keys::secrets::SecretsReply;
use crate::web::http::agents::delivery_of;
use crate::web::http::sides::{Caller, ClientSocket, Computer, HookOutcome, Hooks, Mcp, McpReply, Pictures, Secrets};
use crate::web::security::{allow_phone, device_cookie};

const HOOK_ID: &str = "abcdef1234";
const HOOK_TOKEN: &str = "ttttttttttttttttttttttttttttttttttttttttttt";

#[derive(Default)]
struct HooksFake {
    hooked: RefCell<Vec<String>>,
}

impl Hooks for HooksFake {
    fn run(&self, id: String, token: Secret, body: String, _delivery: Option<String>) -> LocalBoxFuture<'static, HookOutcome> {
        let outcome = if id != HOOK_ID || token.expose() != HOOK_TOKEN {
            HookOutcome::Unknown
        } else if body.contains("refuse-me") {
            HookOutcome::Refused("No such account \"x\". Nothing started.".into())
        } else {
            self.hooked.borrow_mut().push(body);
            HookOutcome::Run(TriggerRunOutcome::Started)
        };
        Box::pin(async move { outcome })
    }
}

#[derive(Default)]
pub struct McpFake {
    pub external: RefCell<Option<String>>,
    /// the notification of the next answer, and what that answer waits for
    pub notifies: RefCell<Option<oneshot::Receiver<()>>>,
    pub sent: Rc<Cell<bool>>,
    /// what a call waits for before it is done, set by a test
    pub slow: RefCell<Option<oneshot::Receiver<()>>>,
    pub done: Rc<Cell<u32>>,
}

impl Mcp for McpFake {
    fn key(&self, session_id: &str) -> Secret {
        Secret::from(format!("key-of-{session_id}"))
    }
    fn known(&self, session_id: &str) -> bool {
        session_id == "s1"
    }
    fn external(&self) -> Option<Secret> {
        self.external.borrow().clone().map(Secret::from)
    }
    fn messenger(&self, bot_id: &str) -> Option<Secret> {
        (bot_id == "bot00001").then(|| Secret::from("bot-key".to_owned()))
    }
    fn handle(&self, caller: Caller, body: String) -> LocalBoxFuture<'static, McpReply> {
        let caller = match caller {
            Caller::Session(id) => json!({ "session": id }),
            Caller::External => json!({ "external": true }),
            Caller::Messenger(bot) => json!({ "messenger": bot }),
        };
        let ready = self.notifies.borrow_mut().take();
        let slow = self.slow.borrow_mut().take();
        let (sent, done) = (self.sent.clone(), self.done.clone());
        sent.set(false);
        Box::pin(async move {
            if let Some(slow) = slow {
                let _ = slow.await;
            }
            done.set(done.get() + 1);
            McpReply {
                status: 200,
                json: (body != "note").then(|| json!({ "caller": caller, "body": body })),
                notification: ready.is_some().then(|| json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" })),
                ready: ready.map(|ready| ready.map(drop).boxed_local()),
                sent: Some(Box::new(move || sent.set(true))),
            }
        })
    }
}

struct Failing;

impl Secrets for Failing {
    fn key(&self, _: &str) -> Secret {
        Secret::from("z".repeat(43))
    }
    fn known(&self, session_id: &str) -> bool {
        session_id == "s1"
    }
    fn answer(&self, _: String, action: String, form: String) -> LocalBoxFuture<'static, SecretsReply> {
        Box::pin(async move {
            assert!(action != "value", "broken");
            SecretsReply { status: 201, text: Secret::from(format!("{action} {form}")) }
        })
    }
    fn run(&self, session_id: String, mut client: ClientSocket) -> LocalBoxFuture<'static, ()> {
        Box::pin(async move { drop(client.send(Message::text(format!("command of {session_id}"))).await) })
    }
}

struct Broken;

impl crate::web::http::sides::Mods for Broken {
    fn kit_dir(&self) -> PathBuf {
        PathBuf::new()
    }
    fn port(&self) -> u16 {
        0
    }
    fn key(&self, _: &str) -> Secret {
        Secret::from("z".repeat(43))
    }
    fn file(&self, _: &str, _: &str) -> Option<PathBuf> {
        panic!("broken")
    }
}

#[derive(Default)]
struct ComputerFake {
    calls: RefCell<Vec<(String, String)>>,
    watchers: RefCell<Vec<Option<String>>>,
}

impl Computer for ComputerFake {
    fn key(&self, session_id: &str) -> Secret {
        Secret::from(format!("computer-{session_id}"))
    }
    fn on(&self, session_id: &str) -> bool {
        session_id == "s1"
    }
    fn handle(&self, session_id: String, body: String) -> LocalBoxFuture<'static, McpReply> {
        self.calls.borrow_mut().push((session_id, body.clone()));
        let (status, json) = if body == "note" { (202, None) } else { (200, Some(json!({ "ok": true }))) };
        Box::pin(async move { McpReply { status, json, notification: None, ready: None, sent: None } })
    }
    fn watch(&self, session_id: &str, device_id: Option<&str>) -> Option<Pictures> {
        if session_id != "s1" {
            return None;
        }
        self.watchers.borrow_mut().push(device_id.map(str::to_owned));
        Some(Box::pin(futures_util::stream::iter([bytes::Bytes::from_static(b"--frame\r\n")])))
    }
    fn icon(&self, session_id: String, bundle_id: String) -> LocalBoxFuture<'static, Option<bytes::Bytes>> {
        let known = session_id == "s1" && bundle_id == "com.apple.Notes";
        Box::pin(async move { known.then(|| bytes::Bytes::from_static(b"icon")) })
    }
}

struct Laptop;

impl crate::web::http::sides::Devices for Laptop {
    fn authenticate(&self, cookie: &str, _: shared::types::DeviceVia) -> Option<String> {
        cookie.strip_suffix("-cookie").map(str::to_owned)
    }
    fn computer(&self, device_id: &str) -> bool {
        device_id == "laptop"
    }
    fn challenge(&self, _: &str) -> String {
        unimplemented!()
    }
    fn proof_valid(&self, _: &str, _: Option<&str>) -> bool {
        unimplemented!()
    }
    fn offer_open(&self, _: shared::types::DeviceVia, _: shared::types::DeviceKind) -> bool {
        unimplemented!()
    }
    fn link(&self, _: Value, _: shared::types::DeviceVia, _: shared::types::DeviceKind) -> LocalBoxFuture<'static, crate::web::http::sides::LinkOutcome> {
        unimplemented!()
    }
    fn claim(&self, _: &Value, _: shared::types::DeviceVia) -> Option<crate::web::http::sides::ClaimOutcome> {
        unimplemented!()
    }
    fn trusted(&self, _: &str) -> bool {
        unimplemented!()
    }
    fn link_trusted(&self, _: &Value, _: shared::types::DeviceVia) -> Option<crate::web::http::sides::ClaimOutcome> {
        unimplemented!()
    }
    fn deny(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
        unimplemented!()
    }
    fn allow(&self, _: &str, _: &str, _: &str, _: &str) -> bool {
        unimplemented!()
    }
    fn resubscribe(&self, _: &str, _: &Value) -> bool {
        unimplemented!()
    }
}

struct Agents {
    site: Site,
    hooks: Rc<HooksFake>,
    mcp: Rc<McpFake>,
    computer: Rc<ComputerFake>,
    logged: Rc<RefCell<Vec<String>>>,
}

async fn agents() -> Agents {
    let (hooks, mcp, computer, logged) = (Rc::new(HooksFake::default()), Rc::new(McpFake::default()), Rc::new(ComputerFake::default()), Rc::new(RefCell::new(Vec::new())));
    let (given, served, apps, kept) = (hooks.clone(), mcp.clone(), computer.clone(), logged.clone());
    let site = site(move |options, _, _| {
        options.hooks = Some(given);
        options.mcp = Some(served);
        options.computer = Some(apps);
        options.secrets = Some(Rc::new(Failing));
        options.mods = Some(Rc::new(Broken));
        options.devices = Some(Rc::new(Laptop));
        options.log = Rc::new(move |message, _| kept.borrow_mut().push(message.to_owned()));
        allow_phone(&mut options.policy.borrow_mut(), "box.example.ts.net");
    })
    .await;
    Agents { site, hooks, mcp, computer, logged }
}

fn hook() -> String {
    format!("/hooks/{HOOK_ID}/{HOOK_TOKEN}")
}

const TUNNEL: (&str, &str) = ("Host", "tunnel.example.com");

/// lets a webhook in under any Host with its token, and nothing else
#[tokio::test]
async fn lets_a_webhook_in_with_its_token() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        assert_eq!(site.post(&hook(), &[TUNNEL], "{\"issue\":\"PROJ-1\"}").await.json(), json!({ "outcome": "started" }));
        assert_eq!(*agents.hooks.hooked.borrow(), ["{\"issue\":\"PROJ-1\"}"]);
        assert_eq!(site.post(&format!("/hooks/{HOOK_ID}/{}", "u".repeat(43)), &[TUNNEL], "{}").await.status, 404);
        assert_eq!(site.post(&hook(), &[("Origin", "https://evil.example")], "{}").await.status, 404, "never from a page");
        assert_eq!(site.get(&hook()).await.status, 404, "POST only");
        assert_eq!(site.post(&hook(), &[("Content-Length", "70000")], "").await.status, 413, "refused on its declared length");
        for wrong in [format!("{}/more", hook()), format!("/hooks/ABCDEF1234/{HOOK_TOKEN}"), format!("/hooks/abc/{HOOK_TOKEN}"), format!("/hooks/{HOOK_ID}/short")] {
            assert_eq!(site.post(&wrong, &[], "{}").await.status, 404, "{wrong}");
        }
        assert_eq!(agents.hooks.hooked.borrow().len(), 1);
        // everything else still needs our Host
        assert_eq!(site.get_with("/", &[TUNNEL]).await.status, 403);
    })
    .await;
}

/// answers 400 with the reason when a call's launch choices are refused, and starts nothing
#[tokio::test]
async fn says_why_a_call_is_refused() {
    local(async {
        let agents = agents().await;
        let refused = agents.site.post(&hook(), &[], "{\"members\":\"refuse-me\"}").await;
        assert_eq!((refused.status, refused.json()), (400, json!({ "error": "No such account \"x\". Nothing started." })));
        assert!(agents.hooks.hooked.borrow().is_empty());
    })
    .await;
}

/// opens a port with the webhooks alone, for a tunnel
#[tokio::test]
async fn opens_a_port_for_the_webhooks_alone() {
    local(async {
        let agents = agents().await;
        let port = agents.site.hooks_port;
        let tunnel = [("Host", "hooks.example.com")];
        assert_eq!(send(port, "POST", &hook(), &tunnel, b"{\"issue\":\"PROJ-2\"}").await.status, 202);
        assert_eq!(*agents.hooks.hooked.borrow(), ["{\"issue\":\"PROJ-2\"}"]);
        assert_eq!(send(port, "POST", &format!("/hooks/{HOOK_ID}/{}", "u".repeat(43)), &tunnel, b"{}").await.status, 404);
        assert_eq!(send(port, "GET", "/", &[], b"").await.status, 404, "not the page");
        assert_eq!(send(port, "POST", "/mcp/s1/key-of-s1", &[], b"{}").await.status, 404, "not the MCP server");
    })
    .await;
}

/// answers a session with its key, the external program once its access is on, and never a page
#[tokio::test]
async fn answers_mcp_to_each_key() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        let call = async |target: &str| site.post(target, &[], "{}").await;
        let ok = site.post("/mcp/s1/key-of-s1", &[("Content-Type", "application/json")], "{\"jsonrpc\":\"2.0\"}").await;
        assert_eq!((ok.status, ok.header("content-type"), ok.json()), (200, "application/json", json!({ "caller": { "session": "s1" }, "body": "{\"jsonrpc\":\"2.0\"}" })));
        assert_eq!(call("/mcp/s1/key-of-s2").await.status, 404);
        assert_eq!(call("/mcp/s2/key-of-s2").await.status, 404, "an unknown session");
        assert_eq!(site.post("/mcp/s1/key-of-s1", &[("Origin", &site.origin())], "{}").await.status, 404);
        assert_eq!(site.post("/mcp/s1/key-of-s1", &[TUNNEL], "{}").await.status, 403, "our Host only");
        assert_eq!(call("/mcp/external/anything").await.status, 404, "off by default");
        assert_eq!(call("/mcp/external/").await.status, 404);
        let key = "k".repeat(43);
        *agents.mcp.external.borrow_mut() = Some(key.clone());
        assert_eq!(call(&format!("/mcp/external/{key}")).await.json()["caller"], json!({ "external": true }));
        assert_eq!(call(&format!("/mcp/external/{}", "j".repeat(43))).await.status, 404);
        assert_eq!(call(&format!("/mcp/external/{key}/more")).await.status, 404);
        *agents.mcp.external.borrow_mut() = None;
        assert_eq!(call(&format!("/mcp/external/{key}")).await.status, 404, "revoked");
        assert_eq!(call("/mcp/messenger/bot00001/bot-key").await.json()["caller"], json!({ "messenger": "bot00001" }));
        assert_eq!(call("/mcp/messenger/bot00001/wrong").await.status, 404);
        assert_eq!(call("/mcp/messenger/bot00001").await.status, 404);
        assert_eq!(call("/mcp/messenger/bot00002/bot-key").await.status, 404, "an unknown bot");
        assert_eq!(call("/mcp").await.status, 200, "no MCP address: the page");
        let other = site.get("/mcp/s1/key-of-s1").await;
        assert_eq!((other.status, other.header("allow")), (405, "POST"));
        // one byte over, so that the server leaves none unread: Windows drops an answer on a connection closed with some
        assert_eq!(site.post("/mcp/s1/key-of-s1", &[], vec![b' '; 256 * 1024 + 1]).await.status, 413);
        assert_eq!(site.post("/mcp/s1/key-of-s1", &[], "note").await.body.len(), 0);
    })
    .await;
}

/// tells the MCP server once its answer is sent
#[tokio::test]
async fn tells_mcp_once_its_answer_is_sent() {
    local(async {
        let agents = agents().await;
        assert_eq!(agents.site.post("/mcp/s1/key-of-s1", &[], "{}").await.status, 200);
        until(|| agents.mcp.sent.get()).await;
    })
    .await;
}

/// answers as an event stream when the MCP server notifies first: the notification at once, the answer once ready
#[tokio::test]
async fn streams_a_notification_before_the_answer() {
    local(async {
        let agents = agents().await;
        let (release, ready) = oneshot::channel();
        *agents.mcp.notifies.borrow_mut() = Some(ready);
        let mut stream = TcpStream::connect(("127.0.0.1", agents.site.port)).await.unwrap();
        stream.write_all(&request(agents.site.port, "POST", "/mcp/s1/key-of-s1", &[], b"{}")).await.unwrap();
        let notification = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/tools/list_changed\"}\n\n";
        let mut data = Vec::new();
        while !String::from_utf8_lossy(&data).contains(notification) {
            let mut chunk = [0; 1024];
            let read = tokio::time::timeout(std::time::Duration::from_secs(10), stream.read(&mut chunk)).await.expect("the notification at once").unwrap();
            assert_ne!(read, 0, "closed before the notification");
            data.extend_from_slice(&chunk[..read]);
        }
        assert!(!agents.mcp.sent.get());
        release.send(()).unwrap();
        stream.read_to_end(&mut data).await.unwrap();
        let answer = parse(&data);
        assert_eq!((answer.status, answer.header("content-type")), (200, "text/event-stream"));
        let payload = json!({ "caller": { "session": "s1" }, "body": "{}" });
        assert_eq!(answer.text(), format!("{notification}event: message\ndata: {payload}\n\n"));
        until(|| agents.mcp.sent.get()).await;
    })
    .await;
}

/// A client that leaves does not cut short what it asked for, as under Node.
#[tokio::test]
async fn finishes_a_call_whose_client_left() {
    local(async {
        let agents = agents().await;
        let (release, slow) = oneshot::channel();
        *agents.mcp.slow.borrow_mut() = Some(slow);
        let mut stream = TcpStream::connect(("127.0.0.1", agents.site.port)).await.unwrap();
        stream.write_all(&request(agents.site.port, "POST", "/mcp/s1/key-of-s1", &[], b"{}")).await.unwrap();
        until(|| agents.mcp.slow.borrow().is_none()).await;
        drop(stream);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        release.send(()).expect("the call still runs");
        until(|| agents.mcp.done.get() == 1).await;
        // the server still answers
        assert_eq!(agents.site.post("/mcp/s1/key-of-s1", &[], "{}").await.status, 200);
    })
    .await;
}

/// keeps the first segment of its address, never the keys after it
#[tokio::test]
async fn logs_the_first_segment_only() {
    local(async {
        let agents = agents().await;
        let key = "z".repeat(43);
        assert_eq!(agents.site.post(&format!("/secrets/s1/{key}/value"), &[], "name=TOKEN").await.status, 500);
        assert_eq!(send(agents.site.mods_port, "GET", &format!("/mods/{key}/ventes/index.html"), &[("Host", "ventes.localhost:0")], b"").await.status, 500);
        assert_eq!(*agents.logged.borrow(), ["request failed: POST /secrets/…", "mod request failed: /mods/…"]);
    })
    .await;
}

#[tokio::test]
async fn hands_a_secrets_form_to_the_session_with_its_key_only() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        let key = "z".repeat(43);
        let answer = site.post(&format!("/secrets/s1/{key}/names"), &[], "a=1&b=%C3%A9").await;
        assert_eq!(
            (answer.status, answer.header("content-type"), answer.header("cache-control"), answer.text().as_str()),
            (201, "text/plain; charset=utf-8", "no-store", "names a=1&b=%C3%A9")
        );
        for wrong in [format!("/secrets/s1/{key}x/names"), format!("/secrets/s2/{key}/names"), format!("/secrets/s1/{key}/names/more")] {
            assert_eq!(site.post(&wrong, &[], "").await.status, 404, "{wrong}");
        }
        assert_eq!(site.get(&format!("/secrets/s1/{key}/names")).await.status, 404);
        assert_eq!(site.post(&format!("/secrets/s1/{key}/names"), &[("Origin", &site.origin())], "").await.status, 404);
        let long = vec![b'a'; 128 * 1024 + 1];
        assert_eq!(site.post(&format!("/secrets/s1/{key}/names"), &[], long).await.status, 413);
    })
    .await;
}

/// answers a session that has it on, with its key
#[tokio::test]
async fn answers_the_computer_server() {
    local(async {
        let agents = agents().await;
        let answer = agents.site.post("/computer/s1/computer-s1", &[], "call").await;
        assert_eq!((answer.status, answer.text().as_str(), answer.header("content-length")), (200, "{\"ok\":true}", "11"));
        assert_eq!(agents.site.post("/computer/s1/computer-s1", &[], "note").await.status, 202);
        assert_eq!(*agents.computer.calls.borrow(), [("s1".to_owned(), "call".to_owned()), ("s1".to_owned(), "note".to_owned())]);
    })
    .await;
}

/// does not exist for a wrong key, a session that has it off, a page or a phone’s name
#[tokio::test]
async fn hides_the_computer_server() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        for target in ["/computer/s1/computer-s2", "/computer/s2/computer-s2", "/computer/s1/computer-s1/more", "/computer/s1/"] {
            assert_eq!(site.post(target, &[], "{}").await.status, 404, "{target}");
        }
        assert_eq!(site.post("/computer/s1/computer-s1", &[("Origin", &site.origin())], "{}").await.status, 404);
        assert_eq!(site.post("/computer/s1/computer-s1", &[("Host", "box.example.ts.net")], "{}").await.status, 404);
        assert_eq!(site.get("/computer/s1/computer-s1").await.status, 405);
        assert!(agents.computer.calls.borrow().is_empty());
    })
    .await;
}

/// shows the picture to a page holding the cookie only
#[tokio::test]
async fn shows_the_computer_picture_to_the_page() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        assert_eq!(site.get("/computer/s1/view").await.status, 401);
        assert!(agents.computer.watchers.borrow().is_empty());
        let view = site.get_with("/computer/s1/view", &[COOKIE]).await;
        assert_eq!((view.status, view.header("content-type"), view.text().as_str()), (200, "multipart/x-mixed-replace; boundary=frame", "--frame\r\n"));
        // which linked device it is, so that revoking it cuts its stream
        let cookie = device_cookie("phone-cookie");
        let phone = [("Host", "box.example.ts.net"), ("Cookie", cookie.expose().split(';').next().unwrap())];
        assert_eq!(site.get_with("/computer/s1/view", &phone).await.status, 200);
        assert_eq!(*agents.computer.watchers.borrow(), [None, Some("phone".to_owned())]);
        assert_eq!(site.get_with("/computer/s2/view", &[COOKIE]).await.status, 404);
    })
    .await;
}

/// gives an app's icon to a page holding the cookie, never to a linked computer
#[tokio::test]
async fn gives_an_apps_icon_to_the_page_only() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        let target = "/computer/s1/icon?app=com.apple.Notes";
        assert_eq!(site.get(target).await.status, 401);
        let icon = site.get_with(target, &[COOKIE]).await;
        assert_eq!((icon.status, icon.header("content-type"), icon.header("x-content-type-options"), icon.text().as_str()), (200, "image/png", "nosniff", "icon"));
        assert_eq!(site.get_with("/computer/s1/icon?app=com.apple.Safari", &[COOKIE]).await.status, 404);
        let cookie = device_cookie("laptop-cookie");
        let laptop = [("Host", "box.example.ts.net"), ("Cookie", cookie.expose().split(';').next().unwrap())];
        assert_eq!(site.get_with(target, &laptop).await.status, 404);
    })
    .await;
}

/// never shows it to a linked computer
#[tokio::test]
async fn never_shows_the_picture_to_a_computer() {
    local(async {
        let agents = agents().await;
        let cookie = device_cookie("laptop-cookie");
        let laptop = [("Host", "box.example.ts.net"), ("Cookie", cookie.expose().split(';').next().unwrap())];
        assert_eq!(agents.site.get_with("/computer/s1/view", &laptop).await.status, 404);
        assert!(agents.computer.watchers.borrow().is_empty());
    })
    .await;
}

const CONNECTION: &str = "0123456789abcdef";

struct ToolsFake;

impl crate::web::http::sides::Tools for ToolsFake {
    fn key(&self, session_id: &str, connection: &str) -> Secret {
        Secret::from(format!("key-of-{session_id}-{connection}"))
    }
    fn known(&self, session_id: &str, _: &str) -> bool {
        session_id == "s1"
    }
    fn relay(&self, _session_id: String, connection: String, request: crate::tools::relay::RelayedRequest) -> LocalBoxFuture<'static, hyper::Response<crate::web::http::Body>> {
        let said = format!("{} {connection} {}", request.method, String::from_utf8_lossy(&request.body));
        Box::pin(async move { crate::web::http::reply::text(hyper::StatusCode::OK, said) })
    }
    fn answer(&self, state: &str, code: Option<&str>, _: Option<&str>) -> crate::tools::connections::SignInAnswer {
        use crate::tools::connections::SignInAnswer;
        match (state, code) {
            ("waited", Some(_)) => SignInAnswer::Done,
            ("waited", None) => SignInAnswer::Refused,
            _ => SignInAnswer::Unknown,
        }
    }
}

async fn with_tools() -> Site {
    site(|options, _, _| {
        options.tools = Some(Rc::new(ToolsFake));
        allow_phone(&mut options.policy.borrow_mut(), "box.example.ts.net");
    })
    .await
}

/// lets a session in to its tools with its key, never a page nor another name
#[tokio::test]
async fn lets_a_session_in_to_its_tools_with_its_key() {
    local(async {
        let site = with_tools().await;
        let at = format!("/relay/s1/{CONNECTION}/key-of-s1-{CONNECTION}");
        assert_eq!(site.post(&at, &[], "{}").await.text(), format!("POST {CONNECTION} {{}}"));
        assert_eq!(site.post(&at, &[("Origin", &site.origin())], "{}").await.status, 404);
        assert_eq!(site.post(&at, &[("Sec-Fetch-Mode", "navigate")], "{}").await.status, 404, "an address opened in a browser");
        assert_eq!(site.post(&at, &[("Host", "box.example.ts.net")], "{}").await.status, 404, "from this computer only");
        assert_eq!(site.post(&at, &[TUNNEL], "{}").await.status, 403);
        assert_eq!(site.post(&format!("{at}/more"), &[], "{}").await.status, 404);
        assert_eq!(site.post(&format!("/relay/s1/{CONNECTION}/key-of-s2-{CONNECTION}"), &[], "{}").await.status, 404);
        assert_eq!(site.post(&format!("/relay/s2/{CONNECTION}/key-of-s2-{CONNECTION}"), &[], "{}").await.status, 404, "a tool this session does not have");
        assert_eq!(site.post("/relay/s1/not-a-connection/key-of-s1-not-a-connection", &[], "{}").await.status, 404);
        let too_big = site.post(&at, &[("Content-Length", "17000000")], "").await;
        assert_eq!(too_big.status, 413);
    })
    .await;
}

/// takes the browser back from a sign-in, and shows nothing it was given
#[tokio::test]
async fn takes_the_browser_back_from_a_sign_in() {
    local(async {
        let site = with_tools().await;
        let done = site.get("/relay/callback?state=waited&code=abc").await;
        assert_eq!(
            (done.status, done.header("content-type"), done.header("cache-control"), done.header("referrer-policy")),
            (200, "text/html; charset=utf-8", "no-store", "no-referrer")
        );
        assert!(done.header("content-security-policy").starts_with("default-src 'none'"));
        assert!(done.text().contains(crate::i18n::st().tools.back.done.title));
        assert_eq!(site.get("/relay/callback?state=waited&error=denied").await.status, 400);
        let unknown = site.get("/relay/callback?state=%3Cscript%3E&code=x").await;
        assert_eq!(unknown.status, 400);
        assert!(!unknown.text().contains("<script>") && !unknown.text().contains("script&gt"), "{}", unknown.text());
        assert_eq!(site.get_with("/relay/callback?state=waited&code=abc", &[TUNNEL]).await.status, 403);
        assert_eq!(site.post("/relay/callback?state=waited&code=abc", &[], "").await.status, 404);
    })
    .await;
}

#[test]
fn reads_what_a_sender_calls_its_delivery() {
    let named = |headers: &'static [(&str, &str)]| delivery_of(|name| headers.iter().find(|(each, _)| *each == name).map(|(_, value)| (*value).to_owned()));
    assert_eq!(named(&[("x-github-delivery", "72d3162e"), ("idempotency-key", "k")]).as_deref(), Some("x-github-delivery:72d3162e"));
    assert_eq!(named(&[("idempotency-key", "72d3162e")]).as_deref(), Some("idempotency-key:72d3162e"));
    let recursive = [("x-gitlab-event-uuid", "13792a34"), ("idempotency-key", "f5e5f430")];
    assert_eq!(delivery_of(|name| recursive.iter().find(|(each, _)| *each == name).map(|(_, value)| (*value).to_owned())).as_deref(), Some("idempotency-key:f5e5f430"));
    assert_eq!(named(&[("x-gitlab-event-uuid", "13792a34")]), None);
    assert_eq!(named(&[("x-github-delivery", ""), ("content-type", "application/json")]), None);
}

#[tokio::test]
async fn opens_a_session_s_command_with_its_key_and_never_to_a_page() {
    local(async {
        let agents = agents().await;
        let site = &agents.site;
        let key = "z".repeat(43);
        let path = format!("/secrets/s1/{key}/run");
        let mut client = open_socket(site.port, &path, &[]).await.unwrap();
        assert_eq!(client.next().await.unwrap().unwrap(), Message::text("command of s1"));
        for wrong in [format!("/secrets/s1/{key}x/run"), format!("/secrets/s2/{key}/run"), format!("/secrets/s1/{key}/value"), format!("{path}/more")] {
            assert_eq!(open_socket(site.port, &wrong, &[]).await.err(), Some(403), "{wrong}");
        }
        assert_eq!(open_socket(site.port, &path, &[("Origin", &site.origin())]).await.err(), Some(403));
        assert_eq!(open_socket(site.port, &path, &[("Host", "evil.example")]).await.err(), Some(403));
        assert_eq!(site.get(&path).await.status, 404);
    })
    .await;
}
