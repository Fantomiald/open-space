//! The program from outside, as whoever starts it sees it: what it prints, what a page hears, how it stops. The contract
//! tests of `contract/` are run on it too, with what still needs a part of the server that is not plugged in.
//!
//! Never with `--open`: it opens a browser of this computer.

// the stand-in for Claude Code is a script that names node on its first line, which Windows does not run as it is
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const PROGRAM: &str = env!("CARGO_BIN_EXE_atrium-server");
const WAIT: Duration = Duration::from_secs(30);

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned()
}

/// The folders and ports of one server.
struct Home {
    root: tempfile::TempDir,
    ports: [u16; 3],
}

impl Home {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for folder in ["home", "office", "work/app", "tmp"] {
            std::fs::create_dir_all(root.path().join(folder)).unwrap();
        }
        let settings = json!({ "onboarded": true, "onboarding": 2, "notifications": false, "language": "en", "autoTag": false,
            "roots": [root.path().join("work")], "defaultFolder": root.path().join("work/app") });
        std::fs::write(root.path().join("office/settings.json"), settings.to_string()).unwrap();
        let held = [0; 3].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
        let ports = held.map(|listener| listener.local_addr().unwrap().port());
        Self { root, ports }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    /// The program with nothing of the caller's environment.
    fn command(&self, args: &[&str]) -> Command {
        let node = Command::new("node").args(["-p", "process.execPath"]).output().expect("node runs the stand-in for Claude Code");
        let node = PathBuf::from(String::from_utf8_lossy(&node.stdout).trim());
        let path = std::env::join_paths([node.parent().unwrap(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap();
        let [port, hooks, mods] = self.ports.map(|port| port.to_string());
        let mut command = Command::new(PROGRAM);
        command
            .args(args)
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.path("home"))
            .env("TMPDIR", self.path("tmp"))
            .env("PORT", port)
            .env("OFFICE_HOOKS_PORT", hooks)
            .env("OFFICE_MODS_PORT", mods)
            .env("OFFICE_DIR", self.path("office"))
            .env("OFFICE_ROOTS", self.path("work"))
            .env("CLAUDE_BIN", repository().join("contract/fake-claude.ts"))
            .stdin(Stdio::null());
        command
    }
}

/// A server that listens; killed when the test ends, however it ends.
struct Server {
    child: Child,
    lines: Receiver<String>,
    printed: Vec<String>,
    link: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(home: &Home, args: &[&str]) -> Self {
        let mut child = home.command(args).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
        let output = child.stdout.take().unwrap();
        let (heard, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if heard.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Self { child, lines, printed: Vec::new(), link: String::new() };
        // the last line of what is printed at startup
        let until = Instant::now() + WAIT;
        while !server.printed.last().is_some_and(|line| line.contains("To stop")) {
            let line = server.lines.recv_timeout(until.saturating_duration_since(Instant::now())).unwrap_or_else(|_| panic!("no link: {:#?}", server.printed));
            server.printed.push(line);
            // the empty line that ends it
        }
        server.link = server.printed.iter().find_map(|line| line.split_whitespace().find(|word| word.contains("/pair?secret="))).expect("the link").to_owned();
        server
    }

    /// Sends `signal` and gives how it ended, within the 10 s a stop has.
    fn stop(&mut self, signal: libc::c_int) -> ExitStatus {
        // SAFETY: the child is ours and not waited for yet
        assert_eq!(unsafe { libc::kill(self.child.id().try_into().unwrap(), signal) }, 0);
        ended(&mut self.child, Duration::from_secs(10))
    }
}

fn ended(child: &mut Child, within: Duration) -> ExitStatus {
    let until = Instant::now() + within;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < until, "still running after {within:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The status line and headers of a GET.
fn get(port: u16, target: &str) -> String {
    let mut socket = TcpStream::connect(("127.0.0.1", port)).unwrap();
    socket.set_read_timeout(Some(WAIT)).unwrap();
    write!(socket, "GET {target} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nconnection: close\r\n\r\n").unwrap();
    let mut answer = Vec::new();
    socket.read_to_end(&mut answer).unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}

struct Page(WebSocketStream<tokio::net::TcpStream>);

impl Page {
    /// A page of this computer: paired by the printed link, then connected.
    async fn connect(home: &Home, server: &Server) -> Self {
        let port = home.ports[0];
        let paired = get(port, &server.link[server.link.find("/pair").unwrap()..]);
        assert!(paired.starts_with("HTTP/1.1 303"), "{paired}");
        let cookie = paired.lines().find_map(|line| line.strip_prefix("set-cookie: ")).expect("a cookie").split(';').next().unwrap().to_owned();
        let mut request = format!("ws://127.0.0.1:{port}/ws").into_client_request().unwrap();
        request.headers_mut().insert("cookie", cookie.parse().unwrap());
        request.headers_mut().insert("origin", format!("http://127.0.0.1:{port}").parse().unwrap());
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        Self(tokio_tungstenite::client_async(request, stream).await.unwrap().0)
    }

    async fn send(&mut self, message: Value) {
        self.0.send(Message::text(message.to_string())).await.unwrap();
    }

    async fn next(&mut self) -> Value {
        loop {
            match tokio::time::timeout(WAIT, self.0.next()).await.expect("a message in time").expect("still connected").unwrap() {
                Message::Text(text) => return serde_json::from_str(&text).unwrap(),
                _ => continue,
            }
        }
    }

    /// The first message that says so.
    async fn wait(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        let until = Instant::now() + WAIT;
        loop {
            let message = self.next().await;
            if wanted(&message) {
                return message;
            }
            assert!(Instant::now() < until, "never said, last: {message}");
        }
    }
}

#[tokio::test]
async fn prints_its_link_and_tells_a_page_what_it_has_hello_first() {
    let home = Home::new();
    let server = Server::start(&home, &[]);
    let [port, ..] = home.ports;
    assert!(server.printed.iter().any(|line| line == &format!("  ->  http://127.0.0.1:{port}  (bookmark it)")), "{:#?}", server.printed);
    assert!(server.printed.iter().any(|line| line.starts_with("  Claude Code 2.")), "{:#?}", server.printed);
    let mut page = Page::connect(&home, &server).await;
    let hello = page.next().await;
    assert_eq!(hello["t"], "hello");
    assert_eq!((&hello["sessions"], &hello["onboarded"], &hello["rootsLocked"], &hello["claude"]["found"]), (&json!([]), &json!(true), &json!(true), &json!(true)));
}

#[tokio::test]
async fn keeps_a_session_and_its_thread_over_a_stop_signal() {
    let home = Home::new();
    let mut server = Server::start(&home, &[]);
    let mut page = Page::connect(&home, &server).await;
    page.send(json!({ "t": "create", "options": { "cwd": home.path("work/app"), "name": "Alpha" } })).await;
    let session = page.wait(|message| message["t"] == "session" && message["session"]["name"] == "Alpha").await;
    let id = session["session"]["id"].clone();
    page.send(json!({ "t": "send", "sessionId": id, "text": "hello" })).await;
    page.wait(|message| message["ev"] == json!({ "k": "say", "who": "chef", "text": "new conversation, you said: hello" })).await;
    page.wait(|message| message["ev"] == json!({ "k": "state", "state": "wait" })).await;
    assert!(server.stop(libc::SIGTERM).success());

    let server = Server::start(&home, &[]);
    let mut page = Page::connect(&home, &server).await;
    let hello = page.next().await;
    assert_eq!((&hello["sessions"][0]["id"], &hello["sessions"][0]["turns"]), (&id, &json!(1)));
    page.send(json!({ "t": "log", "sessionId": id, "after": 0 })).await;
    let log = page.wait(|message| message["t"] == "log").await;
    assert!(log["events"].to_string().contains("new conversation, you said: hello"), "{log}");
}

#[test]
fn ends_with_0_on_every_stop_signal() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        let home = Home::new();
        let status = Server::start(&home, &[]).stop(signal);
        assert!(status.success(), "signal {signal}: {status}");
        assert!(home.path("office/sessions.json").exists(), "signal {signal}: the list is saved");
    }
}

#[test]
fn a_stop_that_comes_before_the_sessions_are_read_leaves_their_file_as_it_is() {
    let home = Home::new();
    let saved = json!({ "sessions": [{ "id": "kept", "name": "Alpha", "cwd": home.path("work/app"), "state": "wait" }] }).to_string();
    std::fs::write(home.path("office/sessions.json"), &saved).unwrap();
    // a Claude Code that takes a second to say its version: the stop comes before anything else is read
    let slow = home.path("slow-claude");
    std::fs::write(&slow, "#!/bin/sh\nsleep 1\necho '2.1.337 (Claude Code)'\n").unwrap();
    std::fs::set_permissions(&slow, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut child = home.command(&[]).env("CLAUDE_BIN", &slow).stdout(Stdio::null()).spawn().unwrap();
    // the secret is made just after the signals are heard
    let until = Instant::now() + WAIT;
    while !home.path("office/secret").exists() {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(10));
    }
    // SAFETY: the child is ours and not waited for yet
    assert_eq!(unsafe { libc::kill(child.id().try_into().unwrap(), libc::SIGTERM) }, 0);
    assert!(ended(&mut child, Duration::from_secs(10)).success());
    assert_eq!(std::fs::read_to_string(home.path("office/sessions.json")).unwrap(), saved);
}

#[test]
fn says_the_port_is_taken_before_anything_of_the_sessions_is_written() {
    let mut home = Home::new();
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    home.ports[0] = held.local_addr().unwrap().port();
    let mut child = home.command(&[]).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    let status = ended(&mut child, WAIT);
    let mut said = String::new();
    child.stderr.take().unwrap().read_to_string(&mut said).unwrap();
    assert_eq!(status.code(), Some(1), "{said}");
    assert!(said.contains(&format!("Port {} is already taken", home.ports[0])), "{said}");
    assert!(!home.path("office/sessions.json").exists());
}

#[test]
fn with_dev_prints_the_address_of_vite() {
    let home = Home::new();
    let server = Server::start(&home, &["--dev"]);
    assert!(server.link.starts_with("http://127.0.0.1:5174/pair?secret="), "{}", server.link);
}

#[test]
fn runs_the_playwright_filter_beside_the_server() {
    let home = Home::new();
    let said = home.command(&["playwright-filter"]).output().unwrap();
    assert!(!said.status.success());
    assert!(String::from_utf8_lossy(&said.stderr).starts_with("usage: atrium-server playwright-filter COMMAND"));
    assert!(!home.path("office/secret").exists(), "no server was started");
}

#[test]
fn the_machine_command_starts_no_server_and_talks_to_the_one_running() {
    let home = Home::new();
    let said = home.command(&["machine", "status"]).output().unwrap();
    assert_eq!(said.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&said.stderr).starts_with("Atrium is not running on port "));
    assert!(!home.path("office/secret").exists(), "no server was started");

    let _server = Server::start(&home, &[]);
    let said = home.command(&["machine", "status"]).output().unwrap();
    assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
    assert!(String::from_utf8_lossy(&said.stdout).starts_with("Remote access is off."));
}

/// The contract tests that need a part of the server not plugged in yet: the start of their title, and the part. A part
/// takes its lines out.
const NOT_PLUGGED_IN: &[(&str, &str)] = &[
    // contract/http.test.ts
    ("a recording sent where its tools are missing", "messengers"),
    // contract/files.test.ts
    ("a session on a branch of its own", "branches"),
    ("a merge with work not committed", "branches"),
    ("a branch thrown away", "branches"),
    ("a session switched off", "branches"),
    // contract/refusals.test.ts
    ("a body too large is refused and nothing is made of it", "messengers"),
    ("without the cookie, or with another, nothing kept is given", "browser, computer"),
    // contract/mcp.test.ts: they call through a bot's door
    ("each caller is listed its tools, word for word", "messengers"),
    ("the tools on sessions", "messengers"),
    ("the tools on sections, tag rules, settings, mods and dashboards", "messengers"),
    ("the tools on triggers, accounts and agents", "messengers"),
    ("the tools on the chat of a bot", "messengers"),
    ("a session takes no right that only the user gives", "messengers"),
    ("every tool of the lists had a good call and a refused one", "messengers"),
    ("a caller and the server agree on a version of the protocol", "messengers"),
    ("only the key of a door opens it, from this computer and no page", "messengers"),
];

/// `cargo test --test contract -- --ignored`, once `npm ci` and `npm run build` are done: kept out of `npm test`, which
/// runs before the build.
#[test]
#[ignore = "needs npm ci and npm run build"]
fn passes_the_contract_tests_of_the_plugged_in_areas() {
    let mut node = Command::new("node");
    node.arg("--test").current_dir(repository()).env("ATRIUM_SERVER_CMD", PROGRAM);
    for (title, _) in NOT_PLUGGED_IN {
        let pattern: String = title.chars().map(|c| if c.is_alphanumeric() || c == ' ' { c.to_string() } else { format!("\\{c}") }).collect();
        node.arg(format!("--test-skip-pattern=/^{pattern}/"));
    }
    let status = node
        .args([
            "contract/session.test.ts",
            "contract/settings.test.ts",
            "contract/files.test.ts",
            "contract/mods.test.ts",
            "contract/agents.test.ts",
            "contract/http.test.ts",
            "contract/refusals.test.ts",
            "contract/automation.test.ts",
            "contract/mcp.test.ts",
        ])
        .status()
        .unwrap();
    assert!(status.success());
}
