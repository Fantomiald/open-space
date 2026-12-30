//! The command run against a server in this process made of the real pieces (the upgrade check,
//! the devices, the message parser, the access states). Tailscale is only what the test says of it.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use crate::devices::rules::{MAX_DEVICES, tailscale_state};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use futures_util::{SinkExt, StreamExt};
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};
use shared::accounts::proof::PROOF_HEADER;
use shared::types::{AccessState, ClientMessage, DeviceKind, DeviceVia, DevicesState, Num, PairingState, Secret, ServeOutcome, TailscaleFacts, TailscaleSeen};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::{JoinHandle, LocalSet, spawn_local};
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};

use super::machine::{Keys, Terminal, run};
use crate::base::environment::Environment;
use crate::devices::linked::devices::{Claim, Devices, Link, offer_url, parse_device_key, parse_link_input};
use crate::web::messages::parse_client_message;
use crate::web::security::{check_upgrade, create_secret, loopback_policy, proof};

const NAME: &str = "box.example.ts.net";
const VIA: DeviceVia = DeviceVia::Tailscale;

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

/// A data folder holding this secret.
fn data_dir(secret: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("secret"), format!("{secret}\n")).unwrap();
    dir
}

#[derive(Default)]
struct Options {
    phone_access: bool,
    language: Option<&'static str>,
    serve_error: Option<&'static str>,
    stops_on: Option<&'static str>,
}

/// The server as the command sees it: what the server answers to these messages.
struct Here {
    secret: Secret,
    port: u16,
    dir: tempfile::TempDir,
    devices: Devices,
    preferences: RefCell<(bool, Option<String>)>,
    seen: TailscaleSeen,
    received: RefCell<Vec<Value>>,
    clients: RefCell<Vec<UnboundedSender<Message>>>,
    stops_on: Option<&'static str>,
}

impl Here {
    fn state(&self) -> String {
        let access = tailscale_state(&TailscaleFacts { seen: self.seen.clone(), enabled: self.preferences.borrow().0 });
        let pairing = match (self.devices.pairing(), &access) {
            (Some(pairing), AccessState::Ready { address }) => Some(PairingState {
                via: pairing.via,
                kind: pairing.kind.clone(),
                url: offer_url(address, &pairing.kind, &pairing.offer_id, pairing.code.expose()),
                expires_at: Num(pairing.expires_at as f64),
                request: pairing.request,
            }),
            _ => None,
        };
        let access = [("tailscale".to_owned(), access)].into_iter().collect();
        let state = DevicesState { devices: self.devices.list(), pairing, max: Num(MAX_DEVICES as f64), access };
        json!({ "t": "devices", "state": state }).to_string()
    }

    fn changed(&self) {
        let state = self.state();
        self.clients.borrow().iter().for_each(|client| drop(client.send(Message::text(state.clone()))));
    }

    fn answer(&self, raw: Value) {
        let message = parse_client_message(&raw, "/h").unwrap_or_else(|| panic!("refused: {raw}"));
        self.received.borrow_mut().push(raw.clone());
        if self.stops_on.is_some_and(|stops| raw["t"] == stops) {
            // their senders gone, the connections end
            self.clients.borrow_mut().clear();
            return;
        }
        match message {
            ClientMessage::Preferences { preferences } => {
                let mut own = self.preferences.borrow_mut();
                if let Some(on) = preferences.phone_access {
                    own.0 = on;
                }
                if let Some(language) = preferences.language {
                    own.1 = Some(language.as_str().to_owned());
                }
            }
            ClientMessage::DeviceOffer { via, kind } => drop(self.devices.create_offer(via, kind)),
            ClientMessage::DeviceOfferCancel => self.devices.cancel_offer(),
            ClientMessage::DeviceDecide { request_id, allow } => drop(self.devices.decide(&request_id, allow)),
            ClientMessage::DeviceRevoke { id } => drop(self.devices.revoke(&id)),
            _ => return,
        }
        self.changed();
    }

    fn got(&self, kind: &str) -> Vec<Value> {
        self.received.borrow().iter().filter(|message| message["t"] == kind).cloned().collect()
    }

    fn env(&self) -> Environment {
        env(self.port, self.dir.path())
    }
}

fn env(port: u16, dir: &std::path::Path) -> Environment {
    Environment::from([("PORT".to_owned(), port.to_string()), ("OFFICE_DIR".to_owned(), dir.to_string_lossy().into_owned()), ("LANG".to_owned(), "en_US.UTF-8".to_owned())])
}

async fn request_head(stream: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") && stream.read_buf(&mut head).await.is_ok_and(|read| read > 0) {}
    String::from_utf8(head).unwrap()
}

async fn prove(stream: &mut TcpStream, secret: &Secret) {
    let asked = request_head(stream).await;
    let nonce = asked.strip_prefix("GET /proof?nonce=").and_then(|rest| rest.split(' ').next()).expect("the proof first").to_owned();
    let proof = proof(secret, &nonce, stream.peer_addr().unwrap(), stream.local_addr().unwrap());
    stream.write_all(format!("HTTP/1.1 204 No Content\r\n{PROOF_HEADER}: {proof}\r\n\r\n").as_bytes()).await.unwrap();
}

async fn serve(here: Rc<Here>, mut stream: TcpStream) {
    prove(&mut stream, &here.secret).await;
    let policy = loopback_policy(&[here.port], here.secret.clone());
    #[allow(clippy::result_large_err)]
    let check = |request: &Request, response: Response| match check_upgrade(&policy, request.headers(), &|_, _| None) {
        Ok(_) => Ok(response),
        Err(_) => {
            let mut refusal = ErrorResponse::new(None);
            *refusal.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
            Err(refusal)
        }
    };
    let Ok(socket) = tokio_tungstenite::accept_hdr_async(stream, check).await else { return };
    let (mut sink, mut source) = socket.split();
    let (send, mut queued) = unbounded_channel();
    let (on, language) = here.preferences.borrow().clone();
    let preferences = match language {
        Some(language) => json!({ "phoneAccess": on, "language": language }),
        None => json!({ "phoneAccess": on }),
    };
    send.send(Message::text(json!({ "t": "hello", "preferences": preferences }).to_string())).unwrap();
    send.send(Message::text(here.state())).unwrap();
    here.clients.borrow_mut().push(send);
    loop {
        tokio::select! {
            biased;
            out = queued.recv() => match out {
                Some(out) => drop(sink.send(out).await),
                None => return,
            },
            heard = source.next() => match heard {
                Some(Ok(Message::Text(text))) => here.answer(serde_json::from_str(&text).unwrap()),
                Some(Ok(_)) => {}
                _ => return,
            },
        }
    }
}

async fn snowkite(options: Options) -> Rc<Here> {
    let secret = create_secret();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let serve_outcome = ServeOutcome { name: NAME.to_owned(), ok: options.serve_error.is_none(), error: options.serve_error.map(str::to_owned) };
    let now = || jiff::Timestamp::now().as_millisecond();
    let here = Rc::new(Here {
        port: listener.local_addr().unwrap().port(),
        dir: data_dir(secret.expose()),
        secret,
        devices: Devices::new(None, now, |_| {}),
        preferences: RefCell::new((options.phone_access, options.language.map(str::to_owned))),
        seen: TailscaleSeen { checked: true, installed: true, name: Some(NAME.to_owned()), serve: Some(serve_outcome), taken: None },
        received: RefCell::default(),
        clients: RefCell::default(),
        stops_on: options.stops_on,
    });
    let accepting = here.clone();
    spawn_local(async move {
        while let Ok((stream, _)) = listener.accept().await {
            spawn_local(serve(accepting.clone(), stream));
        }
    });
    here
}

fn random(bytes: usize) -> String {
    let mut drawn = vec![0; bytes];
    SystemRandom::new().fill(&mut drawn).unwrap();
    B64.encode(drawn)
}

/// A P-256 public key, as another computer's Snowkite sends it.
fn public_key() -> Value {
    let random = SystemRandom::new();
    let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, document.as_ref(), &random).unwrap();
    let point = pair.public_key().as_ref();
    json!({ "kty": "EC", "crv": "P-256", "x": B64.encode(&point[1..33]), "y": B64.encode(&point[33..]) })
}

/// Another computer that was given the address: it asked, and waits for its token.
struct Laptop {
    here: Rc<Here>,
    code: String,
    /// None: its request was not taken
    request: Option<String>,
    digits: String,
}

impl Laptop {
    fn ask(here: &Rc<Here>, url: &str, name: &str) -> Self {
        let (id, code) = url.split_once('#').unwrap().1.split_once('.').unwrap();
        assert!(parse_device_key(&public_key()).is_some());
        let body = json!({ "id": id, "code": code, "nonce": random(32), "name": name, "publicKey": public_key() });
        let outcome = here.devices.link(parse_link_input(&body), &VIA, &DeviceKind::Computer);
        let digits = here.devices.pairing().and_then(|pairing| pairing.request).map(|request| request.code).unwrap_or_default();
        here.changed();
        let request = match outcome {
            Link::Requested { request_id, .. } => Some(request_id),
            _ => None,
        };
        Self { here: here.clone(), code: code.to_owned(), request, digits }
    }

    /// The answer given in Settings on this computer; `told` false: the command has not heard of it yet.
    fn answered_in_settings(&self, allow: bool, told: bool) {
        self.here.devices.decide(self.request.as_ref().unwrap(), allow);
        if told {
            self.here.changed();
        }
    }

    fn claim(&self) -> Claim {
        let claimed = self.here.devices.claim(self.request.as_ref().unwrap(), &self.code, &VIA).unwrap();
        self.here.changed();
        claimed
    }
}

#[derive(Default)]
struct Screen {
    said: RefCell<String>,
    typing: RefCell<Option<UnboundedSender<String>>>,
    interrupt: Rc<Notify>,
    /// whether the reading of the keyboard was started
    listening: Rc<Cell<bool>>,
}

impl Screen {
    fn write(&self, text: &str) {
        self.said.borrow_mut().push_str(text);
    }
}

#[derive(Clone, Default)]
struct Fake(Rc<Screen>);

impl Terminal for Fake {
    fn say(&self, text: &str) {
        self.0.write(&format!("{text}\n"));
    }
    fn complain(&self, text: &str) {
        self.0.write(&format!("{text}\n"));
    }
    fn prompt(&self, text: &str) {
        self.0.write(text);
    }
    fn keyboard(&self) -> Keys {
        let (send, typed) = unbounded_channel();
        *self.0.typing.borrow_mut() = Some(send);
        let listening = self.0.listening.clone();
        Keys { typed, listen: Box::new(move || listening.set(true)) }
    }
    fn interrupt(&self) -> impl Future<Output = ()> + use<> {
        let interrupt = self.0.interrupt.clone();
        async move { interrupt.notified().await }
    }
}

/// The command as typed, run beside the server.
struct Command {
    screen: Fake,
    done: JoinHandle<u8>,
}

impl Command {
    fn start(env: Environment, args: &[&str]) -> Self {
        let screen = Fake::default();
        let terminal = screen.clone();
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let done = spawn_local(async move { run(&args, &env, "/h", &terminal).await });
        Self { screen, done }
    }

    fn said(&self) -> String {
        self.screen.0.said.borrow().clone()
    }

    async fn ended(mut self) -> (u8, String) {
        let code = timeout(Duration::from_secs(20), &mut self.done).await.unwrap_or_else(|_| panic!("still running: {}", self.said())).unwrap();
        (code, self.said())
    }

    fn type_line(&self, line: &str) {
        if let Some(typing) = self.screen.0.typing.borrow().as_ref() {
            let _ = typing.send(line.to_owned());
        }
    }

    fn end_input(&self) {
        self.screen.0.typing.borrow_mut().take();
    }

    fn interrupt(&self) {
        self.screen.0.interrupt.notify_one();
    }

    /// Waits until it has printed this.
    async fn says(&self, wanted: &str) {
        until(|| self.said().contains(wanted), || format!("never said {wanted:?}, but: {}", self.said())).await;
    }

    /// The address `link` printed.
    async fn url(&self) -> String {
        self.says("Waiting for it").await;
        self.said().split_whitespace().find(|word| word.starts_with("https://")).unwrap().to_owned()
    }
}

async fn until(what: impl Fn() -> bool, or: impl Fn() -> String) {
    let end = Instant::now() + Duration::from_secs(5);
    while !what() {
        assert!(Instant::now() < end, "{}", or());
        sleep(Duration::from_millis(5)).await;
    }
}

async fn pause() {
    sleep(Duration::from_millis(100)).await;
}

async fn command(env: Environment, args: &[&str]) -> (u8, String) {
    Command::start(env, args).ended().await
}

async fn linking() -> (Rc<Here>, Command, String) {
    let here = snowkite(Options { phone_access: true, ..Options::default() }).await;
    let command = Command::start(here.env(), &["link"]);
    let url = command.url().await;
    (here, command, url)
}

/// `link`, at its question about a computer that asked.
async fn asked() -> (Rc<Here>, Command, Laptop) {
    let (here, command, url) = linking().await;
    let laptop = Laptop::ask(&here, &url, "Work laptop");
    command.says("y/N").await;
    (here, command, laptop)
}

fn names(devices: &Devices) -> Vec<(String, DeviceKind)> {
    devices.list().into_iter().map(|device| (device.name, device.kind)).collect()
}

/// link prints the address, then the name and the digits, and yes links
#[tokio::test]
async fn link_prints_the_address_and_yes_links() {
    local(async {
        let (here, command, url) = linking().await;
        assert!(url.starts_with(&format!("https://{NAME}/computer#")), "{url}");
        let laptop = Laptop::ask(&here, &url, "Work laptop");
        command.says("Work laptop").await;
        command.says(&format!("{} {}", &laptop.digits[..3], &laptop.digits[3..])).await;
        command.says("y/N").await;
        command.type_line("y");
        until(|| here.devices.pairing().is_some_and(|pairing| pairing.request.is_some_and(|request| request.approved)), || command.said()).await;
        assert!(matches!(laptop.claim(), Claim::Linked { .. }));
        let (code, said) = command.ended().await;
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("Linked: Work laptop"), "{said}");
        assert_eq!(names(&here.devices), [("Work laptop".to_owned(), DeviceKind::Computer)]);
        assert!(!said.contains(here.secret.expose()));
    })
    .await;
}

async fn does_not_link_on(answer: impl Fn(&Command)) {
    local(async {
        let (here, command, laptop) = asked().await;
        answer(&command);
        let (code, said) = command.ended().await;
        assert_eq!(code, 1, "{said}");
        assert!(said.ends_with("Not linked.\n"), "{said}");
        until(|| here.got("deviceDecide").iter().any(|message| message["allow"] == false), || said.clone()).await;
        assert!(matches!(laptop.claim(), Claim::Refused));
        assert!(here.devices.list().is_empty());
    })
    .await;
}

/// link does not link on no
#[tokio::test]
async fn link_does_not_link_on_no() {
    does_not_link_on(|command| command.type_line("n")).await;
}

/// link does not link on an empty line
#[tokio::test]
async fn link_does_not_link_on_an_empty_line() {
    does_not_link_on(|command| command.type_line("")).await;
}

/// link does not link on the end of the input
#[tokio::test]
async fn link_does_not_link_on_the_end_of_the_input() {
    does_not_link_on(Command::end_input).await;
}

/// link does not link on ${what}
#[tokio::test]
async fn link_does_not_link_on_another_word() {
    does_not_link_on(|command| command.type_line("yess")).await;
}

/// link stops asking when a second computer uses the same address
#[tokio::test]
async fn link_stops_asking_on_a_second_computer() {
    local(async {
        let (here, command, url) = linking().await;
        Laptop::ask(&here, &url, "Work laptop");
        command.says("y/N").await;
        Laptop::ask(&here, &url, "Someone else");
        let (code, said) = command.ended().await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("cancelled or timed out"), "{said}");
        assert!(here.devices.list().is_empty());
    })
    .await;
}

/// link stops asking once the computer is accepted in Settings, and says it is linked
#[tokio::test]
async fn link_stops_asking_once_accepted_in_settings() {
    local(async {
        let (here, command, laptop) = asked().await;
        laptop.answered_in_settings(true, true);
        assert!(matches!(laptop.claim(), Claim::Linked { .. }));
        let (code, said) = command.ended().await;
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("Linked: Work laptop") && said.contains("Settings"), "{said}");
        assert!(!said.contains("Not linked") && !said.contains("cancelled or timed out"), "{said}");
        assert!(here.got("deviceDecide").is_empty(), "it answered anyway");
    })
    .await;
}

/// link waits for a computer accepted in Settings to take its access before it says anything
#[tokio::test]
async fn link_waits_for_the_accepted_computer_to_take_its_access() {
    local(async {
        let (_here, command, laptop) = asked().await;
        laptop.answered_in_settings(true, true);
        // the question is gone: what is typed now answers nothing
        pause().await;
        command.type_line("n");
        pause().await;
        assert!(!command.done.is_finished() && !command.said().contains("Linked:") && !command.said().contains("Not linked"), "{}", command.said());
        assert!(matches!(laptop.claim(), Claim::Linked { .. }));
        let (code, said) = command.ended().await;
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("Linked: Work laptop") && !said.contains("Not linked"), "{said}");
    })
    .await;
}

/// link never says "not linked" of a computer Settings accepted before the no arrived
#[tokio::test]
async fn link_never_says_not_linked_of_an_accepted_computer() {
    local(async {
        let (here, command, laptop) = asked().await;
        laptop.answered_in_settings(true, false);
        command.type_line("n");
        until(|| !here.got("deviceDecide").is_empty(), || command.said()).await;
        assert!(matches!(laptop.claim(), Claim::Linked { .. }));
        let (code, said) = command.ended().await;
        assert_eq!(code, 0, "{said}");
        assert!(said.contains("Linked: Work laptop") && !said.contains("Not linked"), "{said}");
    })
    .await;
}

/// link says a request refused in Settings was not linked
#[tokio::test]
async fn link_says_a_request_refused_in_settings_was_not_linked() {
    local(async {
        let (here, command, laptop) = asked().await;
        laptop.answered_in_settings(false, true);
        // the other computer is told: the request is over
        assert!(matches!(laptop.claim(), Claim::Refused));
        let (code, said) = command.ended().await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("Not linked: the request was refused"), "{said}");
        assert!(here.devices.list().is_empty());
    })
    .await;
}

/// what was typed before the question answers nothing
#[tokio::test]
async fn what_was_typed_before_the_question_answers_nothing() {
    local(async {
        let (here, command, url) = linking().await;
        command.type_line("y");
        pause().await;
        assert!(!command.screen.0.listening.get(), "read before there is a question");
        let laptop = Laptop::ask(&here, &url, "Never seen");
        command.says("y/N").await;
        pause().await;
        assert!(command.screen.0.listening.get());
        assert!(here.got("deviceDecide").is_empty(), "approved before it was asked");
        command.type_line("n");
        let (code, said) = command.ended().await;
        assert_eq!(code, 1, "{said}");
        assert!(matches!(laptop.claim(), Claim::Refused));
        assert!(here.devices.list().is_empty());
    })
    .await;
}

/// a server that takes the connection and never answers is given up on, in one line
#[tokio::test]
async fn a_server_that_never_answers_is_given_up_on() {
    local(async {
        let secret = create_secret();
        let known = secret.clone();
        // one never answers the upgrade (a frozen process), the other opens the socket and says nothing
        let frozen = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mute = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ports = [&frozen, &mute].map(|listener| listener.local_addr().unwrap().port());
        spawn_local(async move {
            let mut held = Vec::new();
            while let Ok((stream, _)) = frozen.accept().await {
                held.push(stream);
            }
        });
        spawn_local(async move {
            let mut held = Vec::new();
            while let Ok((mut stream, _)) = mute.accept().await {
                prove(&mut stream, &known).await;
                held.push(tokio_tungstenite::accept_async(stream).await);
            }
        });
        let dir = data_dir(secret.expose());
        let [one, two] = ports.map(|port| Command::start(env(port, dir.path()), &["status"]));
        for command in [one, two] {
            let (code, said) = command.ended().await;
            assert_eq!(code, 1, "{said}");
            assert_eq!(said.trim(), "Snowkite did not answer in time.");
        }
    })
    .await;
}

/// Ctrl-C during link puts the address away
#[tokio::test]
async fn ctrl_c_during_link_puts_the_address_away() {
    local(async {
        let (here, command, _) = linking().await;
        command.interrupt();
        let (code, said) = command.ended().await;
        assert_eq!(code, 130, "{said}");
        assert!(!said.contains("cancelled or timed out"), "{said}");
        assert!(here.devices.pairing().is_none(), "the address stays open");
    })
    .await;
}

/// link says to turn the access on first, and opens nothing
#[tokio::test]
async fn link_says_to_turn_the_access_on_first() {
    local(async {
        let here = snowkite(Options::default()).await;
        let (code, said) = command(here.env(), &["link"]).await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("snowkite-server machine on"), "{said}");
        assert!(here.devices.pairing().is_none());
    })
    .await;
}

fn link_one(here: &Rc<Here>, name: &str) {
    let offer = here.devices.create_offer(VIA, DeviceKind::Computer).unwrap();
    let laptop = Laptop::ask(here, &format!("x#{}.{}", offer.id, offer.code.expose()), name);
    here.devices.decide(laptop.request.as_ref().unwrap(), true);
    assert!(matches!(laptop.claim(), Claim::Linked { .. }));
}

async fn with_laptop() -> Rc<Here> {
    let here = snowkite(Options { phone_access: true, ..Options::default() }).await;
    link_one(&here, "Work laptop");
    here
}

/// link says there is no room for one more
#[tokio::test]
async fn link_says_there_is_no_room() {
    local(async {
        let here = snowkite(Options { phone_access: true, ..Options::default() }).await;
        (0..MAX_DEVICES).for_each(|n| link_one(&here, &format!("Laptop {n}")));
        let (code, said) = command(here.env(), &["link"]).await;
        assert_eq!(code, 1, "{said}");
        assert!(said.starts_with("5 devices are linked already"), "{said}");
        assert!(here.got("deviceOffer").is_empty());
    })
    .await;
}

/// list shows a linked computer and revoke removes it, by a name of several words
#[tokio::test]
async fn list_shows_a_computer_and_revoke_removes_it() {
    local(async {
        let here = with_laptop().await;
        let (code, said) = command(here.env(), &["list"]).await;
        assert_eq!(code, 0, "{said}");
        assert!(said.starts_with("Work laptop (last seen "), "{said}");

        let (code, said) = command(here.env(), &["revoke", "Work", "laptop"]).await;
        assert_eq!((code, said.as_str()), (0, "Unlinked: Work laptop\n"));
        assert!(here.devices.list().is_empty());
        assert_eq!(command(here.env(), &["list"]).await.1, "No computer is linked.\n");
    })
    .await;
}

/// unlink is revoke under another name
#[tokio::test]
async fn unlink_is_revoke() {
    local(async {
        let here = with_laptop().await;
        assert_eq!(command(here.env(), &["unlink", "Work laptop"]).await.0, 0);
        assert!(here.devices.list().is_empty());
    })
    .await;
}

/// revoke of an unknown name changes nothing and says so
#[tokio::test]
async fn revoke_of_an_unknown_name_changes_nothing() {
    local(async {
        let here = with_laptop().await;
        let (code, said) = command(here.env(), &["revoke", "Other"]).await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("Other"), "{said}");
        assert_eq!(here.devices.list().len(), 1);
    })
    .await;
}

/// on waits until ready, prints the address and takes the language of LANG
#[tokio::test]
async fn on_waits_until_ready_and_takes_the_language() {
    local(async {
        let here = snowkite(Options::default()).await;
        let mut env = here.env();
        env.insert("LANG".to_owned(), "fr_FR.UTF-8".to_owned());
        let (code, said) = command(env, &["on"]).await;
        assert_eq!(code, 0, "{said}");
        assert_eq!(said, format!("Accès à distance prêt : https://{NAME}\n"));
        assert_eq!(*here.preferences.borrow(), (true, Some("fr".to_owned())));
    })
    .await;
}

/// on leaves a language already chosen
#[tokio::test]
async fn on_leaves_a_language_already_chosen() {
    local(async {
        let here = snowkite(Options { language: Some("fr"), ..Options::default() }).await;
        let (code, said) = command(here.env(), &["on"]).await;
        assert_eq!(code, 0, "{said}");
        assert_eq!(here.preferences.borrow().1.as_deref(), Some("fr"));
    })
    .await;
}

/// on prints the missing step, with what Tailscale answered
#[tokio::test]
async fn on_prints_the_missing_step() {
    local(async {
        let here = snowkite(Options { serve_error: Some("Access denied: serve config denied"), ..Options::default() }).await;
        let (code, said) = command(here.env(), &["on"]).await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("--operator") && said.contains("Access denied: serve config denied"), "{said}");
        assert!(!here.got("accessRetry").is_empty(), "Tailscale was not asked again");
    })
    .await;
}

/// Snowkite stopping half way is said, never an old state
#[tokio::test]
async fn snowkite_stopping_half_way_is_said() {
    local(async {
        let here = snowkite(Options { stops_on: Some("preferences"), ..Options::default() }).await;
        let (code, said) = command(here.env(), &["on"]).await;
        assert_eq!(code, 1, "{said}");
        assert_eq!(said.trim(), "Snowkite stopped answering.");
    })
    .await;
}

/// Snowkite stopping at the question is said, and nothing is answered
#[tokio::test]
async fn snowkite_stopping_at_the_question_is_said() {
    local(async {
        let (here, command, _laptop) = asked().await;
        here.clients.borrow_mut().clear();
        let (code, said) = command.ended().await;
        assert_eq!(code, 1, "{said}");
        assert!(said.ends_with("Snowkite stopped answering.\n"), "{said}");
    })
    .await;
}

/// off turns the access off
#[tokio::test]
async fn off_turns_the_access_off() {
    local(async {
        let here = snowkite(Options { phone_access: true, ..Options::default() }).await;
        let (code, said) = command(here.env(), &["off"]).await;
        assert_eq!(code, 0, "{said}");
        assert!(!here.preferences.borrow().0);
    })
    .await;
}

/// status says the access and the computers linked
#[tokio::test]
async fn status_says_the_access_and_the_computers() {
    local(async {
        let here = with_laptop().await;
        let (code, said) = command(here.env(), &["status"]).await;
        assert_eq!(code, 0, "{said}");
        assert!(said.contains(&format!("https://{NAME}")) && said.contains("Work laptop"), "{said}");
    })
    .await;
}

/// no server running: one line, exit code 1, no stack trace, no secret
#[tokio::test]
async fn no_server_running_is_one_line() {
    local(async {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
        let secret = create_secret();
        let dir = data_dir(secret.expose());
        for folder in [dir.path().to_owned(), dir.path().join("never-started")] {
            let (code, said) = command(env(port, &folder), &["status"]).await;
            assert_eq!(code, 1, "{said}");
            assert_eq!(said.trim().lines().count(), 1, "{said}");
            assert!(said.contains("not running") && !said.contains(secret.expose()), "{said}");
        }
    })
    .await;
}

/// the secret of another data folder is refused in one line, never printed
#[tokio::test]
async fn the_secret_of_another_data_folder_is_refused() {
    local(async {
        let here = snowkite(Options::default()).await;
        let wrong = create_secret();
        let dir = data_dir(wrong.expose());
        let (code, said) = command(env(here.port, dir.path()), &["status"]).await;
        assert_eq!(code, 1, "{said}");
        assert_eq!(said.trim().lines().count(), 1, "{said}");
        assert!(said.contains("OFFICE_DIR") && !said.contains(wrong.expose()), "{said}");
    })
    .await;
}

#[tokio::test]
async fn a_stranger_on_the_port_is_never_given_the_secret() {
    local(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = spawn_local(async move {
            let mut stream = listener.accept().await.unwrap().0;
            let mut heard = request_head(&mut stream).await;
            stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await.unwrap();
            let mut rest = String::new();
            let _ = stream.read_to_string(&mut rest).await;
            heard.push_str(&rest);
            heard
        });
        let secret = create_secret();
        let dir = data_dir(secret.expose());
        let (code, said) = command(env(port, dir.path()), &["status"]).await;
        assert_eq!(code, 1, "{said}");
        assert!(said.contains("did not prove") && !said.contains(secret.expose()), "{said}");
        let heard = heard.await.unwrap();
        assert!(heard.starts_with("GET /proof?nonce=") && !heard.contains(secret.expose()), "{heard}");
    })
    .await;
}

#[tokio::test]
async fn a_secret_the_app_keeps_sends_to_the_app() {
    local(async {
        let here = snowkite(Options::default()).await;
        let left = data_dir(create_secret().expose());
        let none = tempfile::tempdir().unwrap();
        for dir in [&left, &none] {
            std::fs::write(dir.path().join("secret.sealed"), "made-up").unwrap();
            let (code, said) = command(env(here.port, dir.path()), &["status"]).await;
            assert_eq!(code, 1, "{said}");
            assert!(said.contains("Settings > Devices") && said.trim().lines().count() == 1, "{said}");
        }
    })
    .await;
}

/// without a command, or with an unknown one, it says how to use it
#[tokio::test]
async fn without_a_known_command_it_says_how_to_use_it() {
    local(async {
        for args in [&[][..], &["nope"], &["revoke"]] {
            let (code, said) = command(env(1, std::path::Path::new("/nowhere")), args).await;
            assert_eq!(code, 1, "{said}");
            assert!(said.contains("on|off|link|list|revoke <name>|status"), "{said}");
        }
    })
    .await;
}

/// writes a date as each language does
#[test]
fn writes_a_date_as_each_language_does() {
    use super::words::{en_date, fr_date};
    let zone = jiff::tz::TimeZone::UTC;
    // printed by node 24
    for (at, english, french) in [
        ("2026-12-24T23:00:00Z", "12/24/2026, 11:00:00 PM", "24/12/2026 23:00:00"),
        ("2026-01-05T12:03:09Z", "1/5/2026, 12:03:09 PM", "05/01/2026 12:03:09"),
        ("1970-01-01T00:00:00Z", "1/1/1970, 12:00:00 AM", "01/01/1970 00:00:00"),
    ] {
        let millis = at.parse::<jiff::Timestamp>().unwrap().as_millisecond();
        assert_eq!((en_date(millis, &zone).as_str(), fr_date(millis, &zone).as_str()), (english, french));
    }
}
