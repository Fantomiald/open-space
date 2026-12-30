//! `snowkite-server machine <command>`: what Settings > Devices does to link another computer, for a
//! computer with no screen. It talks to the Snowkite running here as a page of this computer does
//! (ws://127.0.0.1:PORT, its Origin, the cookie of OFFICE_DIR/secret), so the server decides and checks everything. The
//! secret is read and sent, never printed.

use std::collections::HashSet;
use std::future::Future;
use std::io;
use std::path::Path;
use std::time::Duration;

use crate::devices::rules::{OFFER_TTL_MS, spaced_code};
use futures_util::{SinkExt, StreamExt};
use jiff::tz::TimeZone;
use serde_json::Value;
use shared::accounts::proof::{LONGEST_PROOF_ANSWER, proof_of_answer, proof_request};
use shared::lists::i18n::language_of;
use shared::types::{AccessState, AccessWait, ClientMessage, DeviceInfo, DeviceKind, DeviceVia, DevicesState, Language, PairingRequest, PartialPreferences, Secret};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::header::{COOKIE, ORIGIN};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};

use super::words::{Words, words};
use crate::base::config::{Config, load_config};
use crate::base::environment::Environment;
use crate::base::text;
use crate::web::security::keeping::{SEALED_FILE, SECRET_FILE};
use crate::web::security::{SESSION_COOKIE, create_secret, proof, secrets_match};

const ANSWER: Duration = Duration::from_secs(10);
/// the first `tailscale serve` can take a while (the server gives it 15 s)
const START: Duration = Duration::from_secs(60);
/// a reason to wait can be a round old: Tailscale, asked again, has this long to say better
const RECHECK: Duration = Duration::from_secs(5);
/// how long Ctrl-C waits for the server to say the address is put away
const PUT_AWAY: Duration = Duration::from_secs(1);
const OFFER: Duration = Duration::from_millis(OFFER_TTL_MS as u64);
/// a server with many sessions says a lot in its first message
const MAX_MESSAGE: usize = 256_000_000;

/// What the command needs of the terminal.
pub(super) trait Terminal {
    /// A line on stdout.
    fn say(&self, text: &str);
    /// A line on stderr.
    fn complain(&self, text: &str);
    /// The question, the cursor left after it.
    fn prompt(&self, text: &str);
    /// The keyboard, for one question.
    fn keyboard(&self) -> Keys;
    /// Ctrl-C from now on: pressed, it ends the future.
    fn interrupt(&self) -> impl Future<Output = ()> + use<Self>;
}

/// The lines typed, as they come, and what starts the reading once what was typed before is dropped.
pub(super) struct Keys {
    pub typed: UnboundedReceiver<String>,
    pub listen: Box<dyn FnOnce()>,
}

impl Keys {
    /// The yes or no typed to the question; no when the input ended. What was typed before the question is dropped: an
    /// early "y" would accept a computer whose name and code were never read.
    async fn confirmed(mut self, question: &str, terminal: &impl Terminal) -> bool {
        while self.typed.try_recv().is_ok() {}
        (self.listen)();
        terminal.prompt(question);
        let answer = self.typed.recv().await.unwrap_or_default();
        ["y", "yes", "o", "oui"].iter().any(|yes| text::trim(&answer).eq_ignore_ascii_case(yes))
    }
}

/// The connection to the server here, and the last state of the devices it told. A failure is said in one line.
struct Desk {
    socket: WebSocketStream<TcpStream>,
    words: &'static Words,
    state: Option<DevicesState>,
    /// the language chosen in Snowkite here, if any
    chosen_language: Option<String>,
    /// what the server last said went wrong: the reason, when what was asked never happens
    complaint: Option<String>,
    /// closed: the last state known would pass for today's
    lost: bool,
}

async fn proves(stream: &mut TcpStream, secret: &Secret) -> io::Result<bool> {
    let (client, server) = (stream.local_addr()?, stream.peer_addr()?);
    let nonce = create_secret();
    stream.write_all(proof_request(nonce.expose(), server.port()).as_bytes()).await?;
    let mut answer = Vec::new();
    while !answer.windows(4).any(|end| end == b"\r\n\r\n") && answer.len() < LONGEST_PROOF_ANSWER {
        if stream.read_buf(&mut answer).await? == 0 {
            break;
        }
    }
    let answer = String::from_utf8_lossy(&answer);
    Ok(secrets_match(&proof(secret, nonce.expose(), client, server), proof_of_answer(&answer)))
}

impl Desk {
    async fn connect(config: &Config, words: &'static Words) -> Result<Self, String> {
        let not_running = || (words.not_running)(config.port, &config.data_dir.to_string_lossy());
        let sealed = config.data_dir.join(SEALED_FILE).exists();
        let secret = std::fs::read_to_string(config.data_dir.join(SECRET_FILE)).map_err(|_| if sealed { words.in_the_app.to_owned() } else { not_running() })?;
        let port = u16::try_from(config.port).map_err(|_| not_running())?;
        let mut request = format!("ws://127.0.0.1:{port}/ws").into_client_request().map_err(|_| not_running())?;
        let secret = Secret::from(text::trim(&secret).to_owned());
        let mut cookie = HeaderValue::from_str(&format!("{SESSION_COOKIE}={}", secret.expose())).map_err(|_| (words.refused)(config.port))?;
        cookie.set_sensitive(true);
        request.headers_mut().insert(COOKIE, cookie);
        request.headers_mut().insert(ORIGIN, HeaderValue::from_str(&format!("http://127.0.0.1:{port}")).map_err(|_| not_running())?);
        let limits = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
        let opening = async {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
            if !proves(&mut stream, &secret).await? {
                return Ok(None);
            }
            client_async_with_config(request, stream, Some(limits)).await.map(Some)
        };
        let socket = match timeout(ANSWER, opening).await {
            Err(_) => return Err(words.no_answer.to_owned()),
            Ok(Err(tungstenite::Error::Http(_))) if sealed => return Err(words.in_the_app.to_owned()),
            Ok(Err(tungstenite::Error::Http(_))) => return Err((words.refused)(config.port)),
            Ok(Err(_)) => return Err(not_running()),
            Ok(Ok(None)) if sealed => return Err(words.in_the_app.to_owned()),
            Ok(Ok(None)) => return Err((words.stranger)(config.port)),
            Ok(Ok(Some((socket, _)))) => socket,
        };
        let mut desk = Self { socket, words, state: None, chosen_language: None, complaint: None, lost: false };
        desk.current().await?;
        Ok(desk)
    }

    fn heard(&mut self, message: &[u8]) {
        let Ok(mut message) = serde_json::from_slice::<Value>(message) else { return };
        match message["t"].as_str() {
            Some("hello") => self.chosen_language = message["preferences"]["language"].as_str().map(str::to_owned),
            Some("toast") if message["kind"] == "error" => self.complaint = message["text"].as_str().map(str::to_owned),
            Some("devices") => {
                if let Ok(state) = serde_json::from_value(message["state"].take()) {
                    self.state = Some(state);
                }
            }
            _ => {}
        }
    }

    /// The first thing `pick` finds in the devices' state, now or as it changes; fails after `within`.
    async fn until<T>(&mut self, within: Duration, pick: impl Fn(&DevicesState) -> Option<T>) -> Result<T, String> {
        let deadline = Instant::now() + within;
        loop {
            if self.lost {
                return Err(self.words.lost.to_owned());
            }
            if let Some(found) = self.state.as_ref().and_then(&pick) {
                return Ok(found);
            }
            match timeout_at(deadline, self.socket.next()).await {
                Err(_) => return Err(self.complaint.clone().unwrap_or_else(|| self.words.no_answer.to_owned())),
                Ok(Some(Ok(Message::Text(text)))) => self.heard(text.as_bytes()),
                Ok(Some(Ok(Message::Binary(bytes)))) => self.heard(&bytes),
                Ok(Some(Ok(Message::Close(_))) | Some(Err(_)) | None) => self.lost = true,
                Ok(Some(Ok(_))) => {}
            }
        }
    }

    async fn current(&mut self) -> Result<DevicesState, String> {
        self.until(ANSWER, |state| Some(state.clone())).await
    }

    /// A send that fails is a connection lost: the next wait says so.
    async fn send(&mut self, message: ClientMessage) {
        if let Ok(text) = serde_json::to_string(&message) {
            let _ = self.socket.send(Message::text(text)).await;
        }
    }
}

fn tailscale(state: &DevicesState) -> AccessState {
    state.access.get(DeviceVia::Tailscale.as_str()).cloned().unwrap_or(AccessState::Off)
}

fn access_lines(words: &Words, access: &AccessState) -> String {
    match access {
        AccessState::Off => words.off.to_owned(),
        AccessState::Ready { address } => (words.ready)(address),
        AccessState::Waiting { reason, detail } => {
            let said = detail.as_deref().filter(|detail| !detail.is_empty()).map(|detail| format!("\n{}", (words.detail)(detail)));
            format!("{}{}", (words.waiting)(reason), said.unwrap_or_default())
        }
    }
}

fn computers_of(state: &DevicesState) -> impl Iterator<Item = &DeviceInfo> {
    state.devices.iter().filter(|device| device.kind == DeviceKind::Computer)
}

fn list_lines(words: &Words, state: &DevicesState) -> String {
    let zone = TimeZone::system();
    let lines: Vec<String> = computers_of(state).map(|device| (words.computer)(&device.name, device.last_seen_at.0 as i64, &zone)).collect();
    if lines.is_empty() { words.none.to_owned() } else { lines.join("\n") }
}

async fn on(desk: &mut Desk, language: Language, terminal: &impl Terminal) -> Result<u8, String> {
    // a language already chosen there stays: the terminal's is only a first guess
    let language = desk.chosen_language.as_deref().is_none_or(str::is_empty).then_some(language);
    let preferences = PartialPreferences { phone_access: Some(true), language, ..PartialPreferences::default() };
    desk.send(ClientMessage::Preferences { preferences: Box::new(preferences) }).await;
    let settled = |state: &DevicesState| match tailscale(state) {
        AccessState::Off | AccessState::Waiting { reason: AccessWait::Starting, .. } => None,
        access => Some(access),
    };
    let mut access = match desk.until(START, settled).await {
        Ok(access) => access,
        Err(error) => match tailscale(&desk.current().await?) {
            // still off: it was never turned on, and the reason is the error's
            AccessState::Off => return Err(error),
            seen => seen,
        },
    };
    if !matches!(access, AccessState::Ready { .. }) {
        desk.send(ClientMessage::AccessRetry).await;
        let ready = |state: &DevicesState| Some(tailscale(state)).filter(|access| matches!(access, AccessState::Ready { .. }));
        access = match desk.until(RECHECK, ready).await {
            Ok(access) => access,
            Err(_) => tailscale(&desk.current().await?),
        };
    }
    terminal.say(&access_lines(desk.words, &access));
    Ok(u8::from(!matches!(access, AccessState::Ready { .. })))
}

async fn off(desk: &mut Desk, terminal: &impl Terminal) -> Result<u8, String> {
    let preferences = PartialPreferences { phone_access: Some(false), ..PartialPreferences::default() };
    desk.send(ClientMessage::Preferences { preferences: Box::new(preferences) }).await;
    let access = desk.until(ANSWER, |state| Some(tailscale(state)).filter(|access| *access == AccessState::Off)).await?;
    terminal.say(&access_lines(desk.words, &access));
    Ok(0)
}

/// Opens an offer for another computer, prints its address and waits for the one that uses it; None when none does.
async fn request(desk: &mut Desk, before: &DevicesState, terminal: &impl Terminal) -> Result<Option<PairingRequest>, String> {
    desk.send(ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: DeviceKind::Computer }).await;
    // another offer may be shown already (Settings open on this computer): ours is the new one
    let old = before.pairing.as_ref().map(|pairing| pairing.url.expose());
    let url = desk
        .until(ANSWER, |state| {
            let pairing = state.pairing.as_ref().filter(|pairing| pairing.kind == DeviceKind::Computer)?;
            Some(pairing.url.expose()).filter(|url| Some(*url) != old).map(str::to_owned)
        })
        .await?;
    terminal.say(&format!("{}\n\n  {url}\n\n{}", desk.words.paste, desk.words.asking));
    desk.until(OFFER + ANSWER, |state| {
        let ours = state.pairing.as_ref().filter(|pairing| pairing.url.expose() == url);
        match ours {
            Some(ours) if ours.request.is_none() => None,
            _ => Some(ours.and_then(|ours| ours.request.clone())),
        }
    })
    .await
}

/// Shows who asks, takes the answer, and says what became of it as the server tells it: Settings on this computer can
/// answer the same request first. `known`: the devices linked before.
async fn decide(desk: &mut Desk, asking: PairingRequest, keys: Keys, known: &HashSet<String>, terminal: &impl Terminal) -> Result<u8, String> {
    let words = desk.words;
    terminal.say(&format!("\n{}\n{}", (words.request)(&asking.name), (words.compare)(&spaced_code(&asking.code))));
    let waiting =
        |state: &DevicesState| state.pairing.as_ref().and_then(|pairing| pairing.request.as_ref()).filter(|request| request.id == asking.id).map(|request| request.approved);
    // None: answered elsewhere, or nothing left to answer
    let answer = tokio::select! {
        biased;
        _ = desk.until(OFFER + ANSWER, |state| (waiting(state) != Some(false)).then_some(())) => None,
        allow = keys.confirmed(words.confirm, terminal) => Some(allow),
    };
    match answer {
        None => terminal.say(""),
        Some(allow) => desk.send(ClientMessage::DeviceDecide { request_id: asking.id.clone(), allow }).await,
    }

    // over once the request is: an accepted one stays until its computer took its access
    let device = desk.until(OFFER, |state| waiting(state).is_none().then(|| computers_of(state).find(|device| !known.contains(&device.id)).cloned())).await?;
    if let Some(device) = device {
        let linked = if answer == Some(true) { words.linked } else { words.linked_elsewhere };
        terminal.say(&linked(&device.name));
        return Ok(0);
    }
    terminal.say(if answer == Some(false) { words.not_linked } else { words.cancelled });
    Ok(1)
}

async fn link(desk: &mut Desk, terminal: &impl Terminal) -> Result<u8, String> {
    let words = desk.words;
    let before = desk.current().await?;
    let access = tailscale(&before);
    if !matches!(access, AccessState::Ready { .. }) {
        terminal.say(&access_lines(words, &access));
        return Ok(1);
    }
    if before.devices.len() as f64 >= before.max.0 {
        terminal.say(&(words.full)(before.max.0 as u64));
        return Ok(1);
    }
    // Ctrl-C puts the address away rather than leaving it open for its 2 minutes, and says nothing more
    let interrupted = terminal.interrupt();
    let keys = terminal.keyboard();
    let linking = async {
        let Some(asking) = request(desk, &before, terminal).await? else {
            terminal.say(words.cancelled);
            return Ok(1);
        };
        let known = before.devices.iter().map(|device| device.id.clone()).collect();
        decide(desk, asking, keys, &known, terminal).await
    };
    tokio::select! {
        biased;
        () = interrupted => {}
        ended = linking => return ended,
    }
    desk.send(ClientMessage::DeviceOfferCancel).await;
    // leaving at once could reset the connection before the server read this
    let _ = desk.until(PUT_AWAY, |state| state.pairing.is_none().then_some(())).await;
    Ok(130)
}

async fn revoke(desk: &mut Desk, name: &str, terminal: &impl Terminal) -> Result<u8, String> {
    // two computers may give the same name: unlinking both is the safe way round
    let ids: HashSet<String> = computers_of(&desk.current().await?).filter(|device| device.name == name).map(|device| device.id.clone()).collect();
    if ids.is_empty() {
        terminal.say(&(desk.words.unknown)(name));
        return Ok(1);
    }
    for id in &ids {
        desk.send(ClientMessage::DeviceRevoke { id: id.clone() }).await;
    }
    desk.until(ANSWER, |state| (!state.devices.iter().any(|device| ids.contains(&device.id))).then_some(())).await?;
    terminal.say(&(desk.words.revoked)(name));
    Ok(0)
}

#[derive(Clone, Copy)]
enum Command {
    On,
    Off,
    Link,
    Revoke,
    List,
    Status,
}

/// Runs one command; the exit code.
pub(super) async fn run(args: &[String], env: &Environment, home: &str, terminal: &impl Terminal) -> u8 {
    let primary = env.get("LANG").and_then(|lang| lang.split(['.', '_']).next()).unwrap_or_default();
    let language = language_of(&[primary]);
    let words = words(&language);
    let name = args.get(1..).unwrap_or_default().join(" ");
    let command = match args.first().map(String::as_str) {
        Some("on") => Some(Command::On),
        Some("off") => Some(Command::Off),
        Some("link") => Some(Command::Link),
        Some("revoke" | "unlink") if !name.is_empty() => Some(Command::Revoke),
        Some("list") => Some(Command::List),
        Some("status") => Some(Command::Status),
        _ => None,
    };
    let Some(command) = command else {
        terminal.say(words.usage);
        return 1;
    };
    let config = load_config(env, home, Path::exists);
    let ended = async {
        let desk = &mut Desk::connect(&config, words).await?;
        match command {
            Command::On => on(desk, language, terminal).await,
            Command::Off => off(desk, terminal).await,
            Command::Link => link(desk, terminal).await,
            Command::Revoke => revoke(desk, &name, terminal).await,
            Command::List => {
                terminal.say(&list_lines(words, &desk.current().await?));
                Ok(0)
            }
            Command::Status => {
                let state = desk.current().await?;
                terminal.say(&format!("{}\n{}", access_lines(words, &tailscale(&state)), list_lines(words, &state)));
                Ok(0)
            }
        }
    };
    ended.await.unwrap_or_else(|error| {
        terminal.complain(&error);
        1
    })
}
