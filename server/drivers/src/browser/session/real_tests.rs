//! The whole way with what is installed: a real headless Chrome, `npx @playwright/mcp` through the relay, the picture stream
//! and a click sent back. Not run by `npm test` (it needs Chrome, Node and the npm registry):
//!
//!   cargo test --manifest-path server/Cargo.toml -p drivers --lib real_chrome -- --ignored --nocapture
//!
//! OFFICE_CHROME picks the Chrome, FRAME_FILE keeps the last picture.

use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

use futures_util::StreamExt;
use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use shared::types::{BrowserInput, MouseButton, MouseEvent, Num};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::task::{LocalSet, spawn_local};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::Role;

use super::*;
use crate::base::environment;
use crate::base::json::Json;

const PAGE: &str = r#"<!doctype html><title>Try</title><body style="margin:0"><button style="width:100vw;height:100vh;font-size:80px" onclick="this.textContent='clicked '+(++window.n||(window.n=1))">press me</button>"#;

/// The routes the HTTP server will have, as much of them as Playwright asks for.
async fn route(browsers: Rc<Browsers>, port: u16, mut request: Request<Incoming>) -> Result<Response<Full<Bytes>>, Infallible> {
    let answer = |status: u16, body: String| {
        Response::builder().status(status).header("content-type", if body.starts_with('<') { "text/html" } else { "application/json" }).body(Full::new(Bytes::from(body))).unwrap()
    };
    Ok(match request.uri().path() {
        "/page" => answer(200, PAGE.to_owned()),
        "/cdp/json/version/" => match browsers.version("s1", 0).await {
            Ok(mut version) => {
                version["webSocketDebuggerUrl"] = format!("ws://127.0.0.1:{port}/devtools").into();
                answer(200, version.to_string())
            }
            Err(error) => answer(500, error),
        },
        "/devtools" => {
            let key = request.headers()["sec-websocket-key"].as_bytes().to_owned();
            let upgrade = hyper::upgrade::on(&mut request);
            spawn_local(async move {
                let socket = WebSocketStream::from_raw_socket(TokioIo::new(upgrade.await.unwrap()), Role::Server, None).await;
                let upstream = browsers.socket("s1", 0).await.unwrap();
                browsers.connect(socket, &upstream, "s1");
            });
            let accept = tokio_tungstenite::tungstenite::handshake::derive_accept_key(&key);
            Response::builder().status(101).header("connection", "Upgrade").header("upgrade", "websocket").header("sec-websocket-accept", accept).body(Full::default()).unwrap()
        }
        _ => answer(404, "{}".to_owned()),
    })
}

struct Playwright {
    input: tokio::process::ChildStdin,
    output: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    next: u32,
}

impl Playwright {
    async fn say(&mut self, message: Value) {
        self.input.write_all(format!("{message}\n").as_bytes()).await.unwrap();
    }

    async fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        self.say(json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params })).await;
        loop {
            let line = tokio::time::timeout(Duration::from_secs(90), self.output.next_line()).await.expect("Playwright did not answer").unwrap().expect("Playwright stopped");
            let answer: Value = serde_json::from_str(&line).unwrap();
            if answer["id"] == self.next {
                return answer;
            }
        }
    }

    async fn tool(&mut self, name: &str, arguments: Value) -> String {
        let answer = self.ask("tools/call", json!({ "name": name, "arguments": arguments })).await;
        println!("{name}: {}", answer["result"]["content"][0]["text"].as_str().unwrap_or_default().lines().take(14).collect::<Vec<_>>().join(" | "));
        answer["result"]["content"].to_string()
    }
}

/// The Chromes running on a profile of this folder.
fn running(folder: &std::path::Path) -> usize {
    let listed = std::process::Command::new("ps").args(["-axo", "command="]).output().unwrap();
    let profiles = format!("--user-data-dir={}", folder.display());
    String::from_utf8_lossy(&listed.stdout).lines().filter(|line| line.contains(&profiles)).count()
}

async fn picture(viewer: &mut Viewer) -> Vec<u8> {
    let mut last = Vec::new();
    // until the page has stood still for a second
    while let Ok(Some(part)) = tokio::time::timeout(Duration::from_secs(1), viewer.next()).await {
        if part.starts_with(&[0xff, 0xd8]) {
            last = part.to_vec();
        }
    }
    last
}

#[test]
#[ignore = "launches the installed Chrome and npx @playwright/mcp"]
fn real_chrome_is_driven_by_playwright_watched_and_clicked() {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    LocalSet::new().block_on(&runtime, async {
        let folder = tempfile::tempdir().unwrap();
        let profiles = folder.path().join("browsers");
        let browsers = Browsers::new(Options {
            chrome: find_chrome(&environment::current()),
            folder: profiles.clone(),
            on_state: Box::new(|_, _| {}),
            log: Box::new(|what, why| println!("{what}: {why}")),
        });
        assert!(browsers.available(), "no Chrome installed");

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = browsers.clone();
        spawn_local(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let browsers = served.clone();
                let service = service_fn(move |request| route(browsers.clone(), port, request));
                spawn_local(hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), service).with_upgrades());
            }
        });

        let config: Value = serde_json::from_str(&browser_mcp_config(&format!("http://127.0.0.1:{port}/cdp"), &Json::new(), None, None, None)).unwrap();
        let server = &config["mcpServers"]["playwright"];
        let mut child = tokio::process::Command::new(server["command"].as_str().unwrap())
            .args(server["args"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap()))
            .current_dir(folder.path())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut playwright = Playwright { input: child.stdin.take().unwrap(), output: BufReader::new(child.stdout.take().unwrap()).lines(), next: 0 };
        playwright.ask("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "try", "version": "1" } })).await;
        playwright.say(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;

        let page = format!("http://127.0.0.1:{port}/page");
        let seen = playwright.tool("browser_navigate", json!({ "url": page })).await;
        assert!(seen.contains("Try"), "{seen}");
        let mut viewer = browsers.watch("s1").await.unwrap();
        let before = picture(&mut viewer).await;
        assert!(!before.is_empty(), "no picture of the page");

        for r#type in [MouseEvent::Moved, MouseEvent::Pressed, MouseEvent::Released] {
            browsers.input("s1", BrowserInput::Mouse { r#type, x: Num(0.5), y: Num(0.5), button: MouseButton::Left, clicks: Num(1.0), modifiers: Num(0.0) }).await.unwrap();
        }
        let after = picture(&mut viewer).await;
        assert!(!after.is_empty() && after != before, "the picture did not change with the click");
        let seen = playwright.tool("browser_snapshot", json!({})).await;
        assert!(seen.contains("clicked 1"), "{seen}");
        if let Ok(file) = std::env::var("FRAME_FILE") {
            std::fs::write(file, &after[..after.len() - PICTURE_HEAD.len() - 2]).unwrap();
        }

        // the agent's own click: its mouse is drawn in the views
        let reference = seen.split("[ref=").nth(1).and_then(|rest| rest.split(']').next()).expect("a button to press").to_owned();
        playwright.tool("browser_click", json!({ "element": "the button", "ref": reference, "target": reference })).await;
        let pointer = browsers.state("s1").unwrap().pointer.expect("no pointer from Playwright's click");
        println!("pointer {:?} {:?}, clicks {:?}", pointer.x, pointer.y, pointer.clicks);
        println!("running before the Chrome is killed: {}", running(&profiles));

        // the browser dies under Playwright: it connects again at its next call, to a new one
        std::process::Command::new("pkill").args(["-9", "-f", "--", &format!("--user-data-dir={}", profiles.join("s1").display())]).status().unwrap();
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(browsers.state("s1").is_none(), "a dead browser is still shown");
        assert!(tokio::time::timeout(Duration::from_secs(5), async { while viewer.next().await.is_some() {} }).await.is_ok(), "the stream goes on");
        let again = playwright.tool("browser_navigate", json!({ "url": page })).await;
        assert!(again.contains("Try"), "{again}");
        assert!(browsers.state("s1").is_some());

        // a Snowkite started again while the old one's Chrome still holds the profile (a stop that was not clean)
        let next = Browsers::new(Options {
            chrome: find_chrome(&environment::current()),
            folder: profiles.clone(),
            on_state: Box::new(|_, _| {}),
            log: Box::new(|what, why| println!("{what}: {why}")),
        });
        next.ensure("s1").await.expect("the profile is taken back");
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(browsers.state("s1").is_none(), "the old Chrome is still there");

        next.shutdown().await;
        browsers.shutdown().await;
        assert!(running(&profiles) == 0, "Chrome left running after the stop");
        println!("no Chrome left");
    });
}
