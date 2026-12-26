//! The channel to the desktop app when the server runs inside it. The app learns where to open the
//! page, shows the notifications itself and restarts on a new version when asked; it tells the server about that new
//! version. It also seals and opens the values of the keys vault (vault.rs) with safeStorage, which only the app's main
//! process has. One JSON message a line on stdin and stdout, on only when OPEN_SPACE_APP=stdio: the server's own lines go
//! to stderr then, and stdin closed means the app is gone.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde::{Deserialize, Serialize};
use shared::types::{AppUpdate, KeysStorage, Secret};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use crate::base::environment::Environment;
use crate::base::json::{self, Value};

use super::vault::Cipher;

/// From the server to the app.
#[derive(Debug, Serialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum AppMessage {
    /// the link holds what lets a browser in
    Ready {
        link: Secret,
    },
    Notify {
        title: String,
        body: String,
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    Restart,
    Check,
    Seal {
        id: u64,
        text: Secret,
    },
    Open {
        id: u64,
        sealed: Vec<String>,
    },
    /// starts or stops the process that shows the iOS simulators; `light`: the one of the light picture; `id`: which start,
    /// given back in what is told of it
    #[serde(rename = "simulatorHost")]
    SimulatorHost {
        id: u64,
        light: bool,
        on: bool,
    },
    /// starts or stops the process that hears what is dictated (desktop/dictation-host.mjs), its model in `model`
    #[serde(rename = "dictationHost")]
    DictationHost {
        id: u64,
        model: String,
        on: bool,
    },
    /// how many sessions work, and whether that keeps the computer awake
    Host {
        working: usize,
        awake: bool,
    },
}

/// From the app to the server: `sealed` in base64, null when sealing failed; `texts` null where a value could not be
/// opened.
#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum AppNews {
    Update {
        update: AppUpdate,
    },
    Shutdown,
    Sealed {
        id: u64,
        sealed: Option<String>,
    },
    Opened {
        id: u64,
        texts: Vec<Option<Secret>>,
    },
    /// where that process listens, behind an address nobody else knows; null once it stopped on its own
    #[serde(rename = "simulatorHost")]
    SimulatorHost {
        id: u64,
        address: Option<Secret>,
    },
    #[serde(rename = "dictationHost")]
    DictationHost {
        id: u64,
        address: Option<Secret>,
    },
}

/// What the app says that the server acts on.
#[derive(Debug, PartialEq)]
pub enum AppEvent {
    Update(AppUpdate),
    /// the app asks the server to stop, or is gone
    Stop,
}

enum Answer {
    Sealed(Option<String>),
    Opened(Vec<Option<Secret>>),
}

enum Out {
    Line(String),
    Flush(oneshot::Sender<()>),
}

/// How long the last messages have to leave before the server stops anyway.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

pub struct AppPort {
    out: std::sync::mpsc::Sender<Out>,
    next: Cell<u64>,
    /// the seals and opens not answered yet
    waiting: RefCell<HashMap<u64, oneshot::Sender<Answer>>>,
    /// the processes of the simulators asked for and not stopped, which may be told of more than once
    hosts: RefCell<HashMap<u64, UnboundedSender<Option<Secret>>>>,
    gone: Cell<bool>,
}

impl AppPort {
    /// Talks to the app over these two, each read or written on a thread of its own so that the server never waits on a
    /// pipe. To be called on the server's thread, inside its `LocalSet`.
    pub fn new(mut input: impl BufRead + Send + 'static, mut output: impl Write + Send + 'static) -> (Rc<Self>, UnboundedReceiver<AppEvent>) {
        // a line of the app, None once it is gone
        let (heard, mut inbound) = unbounded_channel::<Option<Vec<u8>>>();
        let (out, outbound) = std::sync::mpsc::channel();
        let broken = heard.clone();
        std::thread::spawn(move || {
            for message in outbound {
                match message {
                    Out::Line(line) => {
                        if output.write_all(line.as_bytes()).and_then(|()| output.flush()).is_err() {
                            let _ = broken.send(None);
                            break;
                        }
                    }
                    Out::Flush(written) => {
                        let _ = written.send(());
                    }
                }
            }
        });
        std::thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                let read = matches!(input.read_until(b'\n', &mut line), Ok(read) if read > 0);
                if heard.send(read.then_some(line)).is_err() || !read {
                    break;
                }
            }
        });
        let port = Rc::new(Self { out, next: Cell::new(0), waiting: RefCell::default(), hosts: RefCell::default(), gone: Cell::new(false) });
        let (events, news) = unbounded_channel();
        let hearing = port.clone();
        spawn_local(async move {
            while let Some(Some(line)) = inbound.recv().await {
                hearing.hear(&line, &events);
            }
            // nothing that waits for the app will be answered
            hearing.gone.set(true);
            hearing.waiting.borrow_mut().clear();
            hearing.hosts.borrow_mut().clear();
            let _ = events.send(AppEvent::Stop);
        });
        (port, news)
    }

    fn hear(&self, line: &[u8], events: &UnboundedSender<AppEvent>) {
        let news = std::str::from_utf8(line).ok().and_then(json::parse).and_then(|value: Value| serde_json::from_value(value).ok());
        let answer = match news {
            Some(AppNews::Update { update }) => {
                let _ = events.send(AppEvent::Update(update));
                return;
            }
            Some(AppNews::Shutdown) => {
                let _ = events.send(AppEvent::Stop);
                return;
            }
            Some(AppNews::Sealed { id, sealed }) => (id, Answer::Sealed(sealed)),
            Some(AppNews::Opened { id, texts }) => (id, Answer::Opened(texts)),
            Some(AppNews::SimulatorHost { id, address } | AppNews::DictationHost { id, address }) => {
                if let Some(host) = self.hosts.borrow().get(&id) {
                    let _ = host.send(address);
                }
                return;
            }
            // the line may hold a value: not a word of it
            None => {
                // not eprintln!, which panics once the app, and so the pipe behind stderr, is gone
                let _ = writeln!(io::stderr(), "a message of the app could not be read");
                return;
            }
        };
        if let Some(waiting) = self.waiting.borrow_mut().remove(&answer.0) {
            let _ = waiting.send(answer.1);
        }
    }

    pub fn post(&self, message: AppMessage) {
        // refused once the writer is gone: the app is too, which `Stop` says
        let _ = self.out.send(Out::Line(format!("{}\n", json::stringify(&message))));
    }

    /// Waits for what was posted to be written: before the server exits.
    pub async fn flush(&self) {
        let (written, done) = oneshot::channel();
        if self.out.send(Out::Flush(written)).is_ok() {
            let _ = tokio::time::timeout(FLUSH_TIMEOUT, done).await;
        }
    }

    /// Asks the app for the process of the simulators: its id, and what the app says of it, its address then `None` if it
    /// stops on its own. What it says ends once the process is stopped or the app is gone.
    pub fn start_simulator_host(&self, light: bool) -> (u64, UnboundedReceiver<Option<Secret>>) {
        let (told, news) = unbounded_channel();
        let id = self.next.replace(self.next.get() + 1);
        if !self.gone.get() {
            self.hosts.borrow_mut().insert(id, told);
            self.post(AppMessage::SimulatorHost { id, light, on: true });
        }
        (id, news)
    }

    pub fn stop_simulator_host(&self, id: u64, light: bool) {
        if self.hosts.borrow_mut().remove(&id).is_some() {
            self.post(AppMessage::SimulatorHost { id, light, on: false });
        }
    }

    pub fn start_dictation_host(&self, model: String) -> (u64, UnboundedReceiver<Option<Secret>>) {
        let (told, news) = unbounded_channel();
        let id = self.next.replace(self.next.get() + 1);
        if !self.gone.get() {
            self.hosts.borrow_mut().insert(id, told);
            self.post(AppMessage::DictationHost { id, model, on: true });
        }
        (id, news)
    }

    pub fn stop_dictation_host(&self, id: u64, model: String) {
        if self.hosts.borrow_mut().remove(&id).is_some() {
            self.post(AppMessage::DictationHost { id, model, on: false });
        }
    }

    /// Posts a message that is answered. The answer is an error once the app is gone.
    fn request(&self, message: impl FnOnce(u64) -> AppMessage) -> oneshot::Receiver<Answer> {
        let (waiting, answer) = oneshot::channel();
        if !self.gone.get() {
            let id = self.next.replace(self.next.get() + 1);
            self.waiting.borrow_mut().insert(id, waiting);
            self.post(message(id));
        }
        answer
    }
}

impl Cipher for AppPort {
    fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
        let answer = self.request(|id| AppMessage::Seal { id, text });
        Box::pin(async move {
            match answer.await {
                Ok(Answer::Sealed(Some(sealed))) => Ok(sealed),
                _ => Err("the keychain did not seal the key".to_owned()),
            }
        })
    }

    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
        let count = sealed.len();
        if count == 0 {
            return Box::pin(async { Vec::new() });
        }
        let answer = self.request(|id| AppMessage::Open { id, sealed });
        Box::pin(async move {
            match answer.await {
                Ok(Answer::Opened(texts)) => texts,
                _ => vec![None; count],
            }
        })
    }
}

/// The channel, when the app started the server for it (OPEN_SPACE_APP=stdio). To be called before anything is printed or
/// started: stdin and stdout are the app's alone from then on.
pub fn connect(env: &Environment) -> io::Result<Option<(Rc<AppPort>, UnboundedReceiver<AppEvent>)>> {
    if env.get("OPEN_SPACE_APP").map(String::as_str) != Some("stdio") {
        return Ok(None);
    }
    let (input, output) = take_stdio()?;
    Ok(Some(AppPort::new(BufReader::new(input), output)))
}

/// stdin and stdout under new descriptors that no child process inherits; in their place, nothing to read and stderr: what
/// the server or a program it starts prints never lands in the channel, nor does one of them read the app's messages.
#[cfg(unix)]
fn take_stdio() -> io::Result<(File, File)> {
    use std::os::fd::{AsFd, AsRawFd};

    io::stdout().flush()?;
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    let nothing = File::open("/dev/null")?;
    // SAFETY: dup2 on descriptors held open here and the three standard ones
    if unsafe { libc::dup2(nothing.as_raw_fd(), 0) < 0 || libc::dup2(2, 1) < 0 } {
        return Err(io::Error::last_os_error());
    }
    Ok((input, output))
}

/// The same on Windows: the standard handles are replaced, and the ones of the app are no longer inherited.
#[cfg(windows)]
fn take_stdio() -> io::Result<(File, File)> {
    use std::os::windows::io::{AsHandle, AsRawHandle, IntoRawHandle};
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::System::Console::{STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};

    io::stdout().flush()?;
    // a duplicate made this way is not inherited
    let input = File::from(io::stdin().as_handle().try_clone_to_owned()?);
    let output = File::from(io::stdout().as_handle().try_clone_to_owned()?);
    // never closed: it stays the server's stdin
    let nothing = File::open("NUL")?.into_raw_handle();
    // SAFETY: handles of this process, open for as long as it runs
    let done = unsafe {
        SetHandleInformation(io::stdin().as_raw_handle(), HANDLE_FLAG_INHERIT, 0) != 0
            && SetHandleInformation(io::stdout().as_raw_handle(), HANDLE_FLAG_INHERIT, 0) != 0
            && SetStdHandle(STD_INPUT_HANDLE, nothing) != 0
            && SetStdHandle(STD_OUTPUT_HANDLE, io::stderr().as_raw_handle()) != 0
    };
    if done { Ok((input, output)) } else { Err(io::Error::last_os_error()) }
}

/// Where the app keeps the vault and how it seals it: none without the app or a real keyring.
pub fn vault_place(in_app: bool, env: &Environment) -> Option<(PathBuf, KeysStorage)> {
    let storage = match env.get("OPEN_SPACE_VAULT_STORAGE")?.as_str() {
        "keychain" => KeysStorage::Keychain,
        "windows" => KeysStorage::Windows,
        "linux" => KeysStorage::Linux,
        _ => return None,
    };
    let file = env.get("OPEN_SPACE_VAULT").filter(|file| !file.is_empty() && in_app)?;
    Some((PathBuf::from(file), storage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Stdio;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use tokio::sync::mpsc::UnboundedReceiver;
    use tokio::task::{LocalSet, spawn_local, yield_now};

    // In memory rather than OS pipes: a program another test starts may hold a pipe's end for a moment (a Mac cannot make
    // a pipe no child inherits in one step), and the end never comes. The real descriptors are tried in a process of its
    // own, at the bottom.
    /// What the server reads from the app: the end once the app drops its side.
    struct Reads(Receiver<Vec<u8>>, Vec<u8>);

    impl Read for Reads {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                self.1 = self.0.recv().unwrap_or_default();
            }
            let read = self.1.len().min(buffer.len());
            buffer[..read].copy_from_slice(&self.1[..read]);
            self.1.drain(..read);
            Ok(read)
        }
    }

    /// What the server writes to the app: a broken pipe once the app no longer listens.
    struct Writes(Sender<String>);

    impl Write for Writes {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.send(String::from_utf8_lossy(bytes).into_owned()).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The app's end of the channel.
    struct App {
        to_server: Sender<Vec<u8>>,
        from_server: Receiver<String>,
    }

    impl App {
        fn says(&mut self, line: &str) {
            self.to_server.send(format!("{line}\n").into_bytes()).unwrap();
        }

        /// The next message of the server, once it has been written.
        async fn hears(&mut self) -> Value {
            yield_now().await;
            let line = self.from_server.recv_timeout(Duration::from_secs(20)).expect("a message");
            assert!(line.ends_with('\n'), "{line:?}");
            json::parse(&line).unwrap()
        }
    }

    fn connected() -> (App, Rc<AppPort>, UnboundedReceiver<AppEvent>) {
        let (to_server, server_reads) = channel();
        let (server_writes, from_server) = channel();
        let (port, events) = AppPort::new(BufReader::new(Reads(server_reads, Vec::new())), Writes(server_writes));
        (App { to_server, from_server }, port, events)
    }

    fn secret(value: &str) -> Secret {
        Secret::from(value.to_owned())
    }

    fn exposed(texts: &[Option<Secret>]) -> Vec<Option<&str>> {
        texts.iter().map(|text| text.as_ref().map(Secret::expose)).collect()
    }

    async fn local<F: Future>(test: F) -> F::Output {
        // a test that waits for what never comes fails rather than hang the run
        LocalSet::new().run_until(async { tokio::time::timeout(Duration::from_secs(20), test).await.expect("answered in time") }).await
    }

    #[tokio::test]
    async fn says_each_message_on_a_line_as_today() {
        local(async {
            let (mut app, port, _events) = connected();
            for (message, said) in [
                (AppMessage::Ready { link: secret("http://127.0.0.1:4848/pair?k=abc") }, json!({ "t": "ready", "link": "http://127.0.0.1:4848/pair?k=abc" })),
                (
                    AppMessage::Notify { title: "Ada".to_owned(), body: "two\nlines".to_owned(), session_id: "s1".to_owned() },
                    json!({ "t": "notify", "title": "Ada", "body": "two\nlines", "sessionId": "s1" }),
                ),
                (AppMessage::Restart, json!({ "t": "restart" })),
                (AppMessage::Check, json!({ "t": "check" })),
            ] {
                port.post(message);
                assert_eq!(app.hears().await, said);
            }
            port.flush().await;
        })
        .await;
    }

    #[tokio::test]
    async fn seals_and_opens_through_the_app_answers_in_any_order() {
        local(async {
            let (mut app, port, _events) = connected();
            let (first, second) = (spawn_local(port.seal(secret("one"))), spawn_local(port.seal(secret("two"))));
            let opening = spawn_local(port.open(vec!["b25l".to_owned(), "dHdv".to_owned()]));
            assert_eq!(app.hears().await, json!({ "t": "seal", "id": 0, "text": "one" }));
            assert_eq!(app.hears().await, json!({ "t": "seal", "id": 1, "text": "two" }));
            assert_eq!(app.hears().await, json!({ "t": "open", "id": 2, "sealed": ["b25l", "dHdv"] }));
            app.says(r#"{"t":"opened","id":2,"texts":["one",null]}"#);
            app.says(r#"{"t":"sealed","id":1,"sealed":null}"#);
            app.says(r#"{"t":"sealed","id":0,"sealed":"AAAA"}"#);
            assert_eq!(first.await.unwrap(), Ok("AAAA".to_owned()));
            assert_eq!(second.await.unwrap(), Err("the keychain did not seal the key".to_owned()));
            assert_eq!(exposed(&opening.await.unwrap()), [Some("one"), None]);
            // nothing to open: the app is not asked
            assert!(port.open(vec![]).await.is_empty());
            port.post(AppMessage::Check);
            assert_eq!(app.hears().await, json!({ "t": "check" }));
        })
        .await;
    }

    #[tokio::test]
    async fn asks_for_the_process_of_the_simulators_and_hears_of_it_until_it_is_stopped() {
        local(async {
            let (mut app, port, _events) = connected();
            let (id, mut news) = port.start_simulator_host(true);
            assert_eq!(app.hears().await, json!({ "t": "simulatorHost", "id": id, "light": true, "on": true }));
            app.says(&json!({ "t": "simulatorHost", "id": id + 1, "light": true, "address": "http://127.0.0.1:1/other" }).to_string());
            app.says(&json!({ "t": "simulatorHost", "id": id, "light": true, "address": "http://127.0.0.1:1/secret" }).to_string());
            assert_eq!(news.recv().await.map(|told| told.map(|address| address.expose().to_owned())), Some(Some("http://127.0.0.1:1/secret".to_owned())));
            app.says(&json!({ "t": "simulatorHost", "id": id, "light": true, "address": null }).to_string());
            assert_eq!(news.recv().await, Some(None));
            port.stop_simulator_host(id, true);
            assert_eq!(app.hears().await, json!({ "t": "simulatorHost", "id": id, "light": true, "on": false }));
            assert_eq!(news.recv().await, None);
            // stopped twice: said once
            port.stop_simulator_host(id, true);
            port.post(AppMessage::Check);
            assert_eq!(app.hears().await, json!({ "t": "check" }));
            let (_, mut left) = port.start_simulator_host(false);
            app.hears().await;
            drop(app.to_server);
            assert_eq!(left.recv().await, None, "nothing waits for an app that is gone");
        })
        .await;
    }

    #[tokio::test]
    async fn hands_over_the_news_and_takes_no_notice_of_what_it_cannot_read() {
        local(async {
            let (mut app, port, mut events) = connected();
            let waiting = spawn_local(port.seal(secret("one")));
            for line in ["not json", "7", r#"{"t":"later"}"#, r#"{"t":"sealed","id":99,"sealed":"x"}"#, r#"{"t":"update","update":{"state":"odd"}}"#, ""] {
                app.says(line);
            }
            app.says(r#"{"t":"update","update":{"state":"ready","version":"2.0.0"}}"#);
            assert_eq!(events.recv().await, Some(AppEvent::Update(AppUpdate::Ready { version: "2.0.0".to_owned() })));
            app.says(r#"{"t":"shutdown"}"#);
            assert_eq!(events.recv().await, Some(AppEvent::Stop));
            // the app is still there while the server stops: a key being saved is still sealed
            app.says(r#"{"t":"sealed","id":0,"sealed":"AAAA"}"#);
            assert_eq!(waiting.await.unwrap(), Ok("AAAA".to_owned()));
        })
        .await;
    }

    #[tokio::test]
    async fn stops_the_server_and_fails_what_waits_when_the_app_is_gone() {
        local(async {
            let (mut app, port, mut events) = connected();
            let sealing = spawn_local(port.seal(secret("tok-123456")));
            let opening = spawn_local(port.open(vec!["b25l".to_owned()]));
            app.hears().await;
            app.hears().await;
            drop(app.to_server);
            assert_eq!(events.recv().await, Some(AppEvent::Stop));
            assert_eq!(sealing.await.unwrap(), Err("the keychain did not seal the key".to_owned()));
            assert_eq!(exposed(&opening.await.unwrap()), [None]);
            // asked once it is gone: answered at once, not waited for
            assert!(port.seal(secret("tok-123456")).await.is_err());
            assert_eq!(exposed(&port.open(vec!["b25l".to_owned()]).await), [None]);
            port.post(AppMessage::Check);
            port.flush().await;
        })
        .await;
    }

    #[tokio::test]
    async fn counts_an_app_that_no_longer_listens_as_gone() {
        local(async {
            let (app, port, mut events) = connected();
            drop(app.from_server);
            assert!(port.seal(secret("one")).await.is_err());
            assert_eq!(events.recv().await, Some(AppEvent::Stop));
            port.flush().await;
        })
        .await;
    }

    #[test]
    fn shows_no_secret_in_a_debug_print() {
        let said = format!("{:?}", [AppMessage::Ready { link: secret("http://x/pair?k=abc123") }, AppMessage::Seal { id: 1, text: secret("tok-123456") }]);
        assert!(!said.contains("abc123") && !said.contains("tok-123456"), "{said}");
    }

    #[test]
    fn keeps_a_vault_only_inside_the_app_with_a_real_keyring() {
        let env = |pairs: &[(&str, &str)]| pairs.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect::<Environment>();
        let full = env(&[("OPEN_SPACE_VAULT", "/data/vault.json"), ("OPEN_SPACE_VAULT_STORAGE", "keychain")]);
        assert_eq!(vault_place(true, &full), Some((PathBuf::from("/data/vault.json"), KeysStorage::Keychain)));
        assert_eq!(vault_place(false, &full), None);
        for (storage, kept) in [("windows", true), ("linux", true), ("memory", false), ("", false)] {
            assert_eq!(vault_place(true, &env(&[("OPEN_SPACE_VAULT", "/v"), ("OPEN_SPACE_VAULT_STORAGE", storage)])).is_some(), kept, "{storage}");
        }
        assert_eq!(vault_place(true, &env(&[("OPEN_SPACE_VAULT", ""), ("OPEN_SPACE_VAULT_STORAGE", "linux")])), None);
        assert_eq!(vault_place(true, &env(&[("OPEN_SPACE_VAULT_STORAGE", "linux")])), None);
    }

    #[tokio::test]
    async fn takes_the_channel_only_when_asked_to() {
        for value in ["", "1", "STDIO"] {
            let env: Environment = [("OPEN_SPACE_APP".to_owned(), value.to_owned())].into_iter().collect();
            assert!(connect(&env).unwrap().is_none(), "{value}");
        }
        assert!(connect(&Environment::new()).unwrap().is_none());
    }

    const CHILD: &str = "ATRIUM_TEST_APP_CHILD";

    /// The server's side of `keeps_stdin_and_stdout_for_the_app_alone`, run in a process of its own.
    #[tokio::test]
    async fn the_server_of_the_channel_test() {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        local(async {
            let env: Environment = [("OPEN_SPACE_APP".to_owned(), "stdio".to_owned())].into_iter().collect();
            let (port, mut events) = connect(&env).unwrap().expect("asked to");
            println!("a line of the log");
            // what the server starts inherits neither end of the channel
            #[cfg(unix)]
            assert!(std::process::Command::new("sh").args(["-c", "echo said by a child; cat"]).status().unwrap().success());
            port.post(AppMessage::Ready { link: secret("link") });
            while let Some(event) = events.recv().await {
                match event {
                    AppEvent::Update(_) => port.post(AppMessage::Check),
                    AppEvent::Stop => break,
                }
            }
            port.post(AppMessage::Restart);
            port.flush().await;
        })
        .await;
    }

    #[test]
    fn keeps_stdin_and_stdout_for_the_app_alone() {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "keys::app_port::tests::the_server_of_the_channel_test", "--nocapture"])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
        // the test runner said its own lines before the channel was taken
        let mut heard = vec![lines.by_ref().find(|line| line.ends_with('}')).expect("ready")];
        writeln!(input, r#"{{"t":"update","update":{{"state":"checking"}}}}"#).unwrap();
        heard.push(lines.next().unwrap());
        // the app goes: its end of the pipe closes
        drop(input);
        heard.extend(lines);
        let said = child.wait_with_output().unwrap();
        let log = String::from_utf8_lossy(&said.stderr);
        assert!(said.status.success(), "{log}");
        assert!(heard[0].ends_with(r#"{"t":"ready","link":"link"}"#), "{heard:?}");
        assert_eq!(heard[1..], [r#"{"t":"check"}"#, r#"{"t":"restart"}"#], "{log}");
        assert!(log.contains("a line of the log"), "{log}");
        #[cfg(unix)]
        assert!(log.contains("said by a child"), "{log}");
    }
}
