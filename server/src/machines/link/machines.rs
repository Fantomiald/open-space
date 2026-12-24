//! server/machines.ts: the machines this computer drives, in OFFICE_DIR/machines.json (0600): for each, the cookie it
//! gave and the private half of the key this computer made for it. This computer is the client here: it pairs as the
//! devices of another computer expect, over https to the machine's Tailscale name, certificate always checked.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;
use std::pin::pin;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http1;
use hyper::header::{CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HOST, ORIGIN, SET_COOKIE};
use hyper_util::rt::TokioIo;
use p256::SecretKey;
use p256::elliptic_curve::sec1::ToSec1Point as _;
use ring::rand::{SecureRandom as _, SystemRandom};
use serde::Serialize;
use serde_json::{Map, Value, json};
use shared::accounts::devices::{OFFER_TTL_MS, device_name, verification_code};
use shared::accounts::machines::{MAX_MACHINES, is_machine_id, machine_address, parse_offer_link};
use shared::types::Secret;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use url::Url;

use crate::base::environment::Environment;
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::{json as js, now_ms, text};
use crate::devices::push::{Pipe, tls};
use crate::i18n::st;
use crate::web::security::DEVICE_COOKIE;

/// the longest answer read from a machine's pairing and challenge endpoints
const MAX_ANSWER: usize = 4096;
const ANSWER: Duration = Duration::from_secs(20);

/// How a connection to a machine is opened: [`Tls`], but for the tests.
pub trait Dial {
    /// A stream to the machine of that name, what goes through it for that machine alone.
    fn dial(&self, hostname: &str) -> LocalBoxFuture<'static, io::Result<Pipe>>;
}

/// TLS to the machine's name, on port 443, the certificate always checked.
pub struct Tls(TlsConnector);

impl Tls {
    /// `environment`: the server's, for the extra authorities it names to Node.
    pub fn new(environment: &Environment) -> Self {
        Self(tls(environment, &[]))
    }

    /// TLS over `pipe`, refused unless an authority known here signed a certificate of that name.
    pub fn secure(&self, hostname: &str, pipe: Pipe) -> LocalBoxFuture<'static, io::Result<Pipe>> {
        let (connector, name) = (self.0.clone(), ServerName::try_from(hostname.to_owned()));
        Box::pin(async move {
            let name = name.map_err(|_| io::Error::other("not a host name"))?;
            Ok(Box::new(connector.connect(name, pipe).await?) as Pipe)
        })
    }
}

impl Dial for Tls {
    fn dial(&self, hostname: &str) -> LocalBoxFuture<'static, io::Result<Pipe>> {
        let (connector, host) = (Self(self.0.clone()), hostname.to_owned());
        Box::pin(async move {
            let stream = TcpStream::connect((host.as_str(), 443)).await?;
            connector.secure(&host, Box::new(stream)).await
        })
    }
}

/// The key this computer made for a machine, its private half included (JWK), as the file holds it.
#[derive(Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PrivateKey(Map<String, Value>);

impl std::fmt::Debug for PrivateKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PrivateKey")
    }
}

impl PrivateKey {
    fn new() -> Self {
        let key = new_key();
        let point = key.public_key().to_sec1_point(false);
        let part = |bytes: &[u8]| Value::from(BASE64URL.encode(bytes));
        let (x, y) = (part(&point.as_bytes()[1..33]), part(&point.as_bytes()[33..]));
        let mut jwk = Map::new();
        jwk.extend([("kty".to_owned(), "EC".into()), ("x".to_owned(), x), ("y".to_owned(), y), ("crv".to_owned(), "P-256".into())]);
        jwk.insert("d".to_owned(), part(&key.to_bytes()));
        Self(jwk)
    }

    /// The public half, as a machine is given it.
    fn public(&self) -> Value {
        json!({ "kty": "EC", "crv": "P-256", "x": self.0.get("x"), "y": self.0.get("y") })
    }

    /// The private key itself; None when the file holds something else.
    pub(super) fn key(&self) -> Option<SecretKey> {
        SecretKey::from_slice(&BASE64URL.decode(self.0.get("d")?.as_str()?).ok()?).ok()
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

fn new_key() -> SecretKey {
    loop {
        if let Ok(key) = SecretKey::from_slice(&random::<32>()) {
            return key;
        }
    }
}

/// `cookie` and `key` go once the machine no longer knows this computer: the entry stays for the user to see.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookie: Option<Secret>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<PrivateKey>,
    /// what another version wrote beside them
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// `^[\w-]{12}\.[\w-]{43}$`
fn is_cookie(cookie: &str) -> bool {
    let drawn = |part: &str, length| part.len() == length && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    cookie.split_once('.').is_some_and(|(id, token)| drawn(id, 12) && drawn(token, 43))
}

/// A machine as stored, without what does not check out; None for an entry that is none.
fn stored_machine(raw: &Value) -> Option<Machine> {
    let mut rest = raw.as_object()?.clone();
    let [id, name, address, cookie, key] = ["id", "name", "address", "cookie", "key"].map(|field| rest.shift_remove(field).unwrap_or_default());
    let id = id.as_str().filter(|id| is_machine_id(id))?.to_owned();
    let address = address.as_str().filter(|address| machine_address(address).as_deref() == Some(address))?.to_owned();
    let name = device_name(&name)?;
    let cookie = cookie.as_str().filter(|cookie| is_cookie(cookie));
    let (cookie, key) = match (cookie, key) {
        (Some(cookie), Value::Object(key)) => (Some(Secret::from(cookie.to_owned())), Some(PrivateKey(key))),
        _ => (None, None),
    };
    Some(Machine { id, name, address, cookie, key, rest })
}

/// What a machine answered. No `Debug`: a claim's cookies open it.
pub struct Answer {
    pub status: u16,
    /// empty when it is no JSON object
    pub body: Map<String, Value>,
    pub cookies: Vec<String>,
}

async fn exchange(dial: &dyn Dial, address: &str, path: &str, body: Option<&Value>, cookie: Option<&Secret>) -> io::Result<Answer> {
    let hostname = hostname(address).ok_or_else(|| io::Error::other("not the address of a machine"))?;
    let sent = body.map(js::stringify).unwrap_or_default();
    let mut request = hyper::Request::post(path)
        .header(HOST, &hostname)
        .header(ORIGIN, address)
        .header(CONTENT_TYPE, "application/json")
        .header(CONTENT_LENGTH, sent.len())
        .header(CONNECTION, "close");
    if let Some(cookie) = cookie {
        request = request.header(COOKIE, format!("{DEVICE_COOKIE}={}", cookie.expose()));
    }
    let request = request.body(Full::new(Bytes::from(sent))).map_err(io::Error::other)?;
    // a connection of its own each time: a pooled one may have died while the computer slept
    let pipe = dial.dial(&hostname).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(pipe)).await.map_err(io::Error::other)?;
    let answered = async {
        let response = sender.send_request(request).await.map_err(io::Error::other)?;
        let status = response.status().as_u16();
        let cookies = response.headers().get_all(SET_COOKIE).iter().filter_map(|value| value.to_str().ok()).map(str::to_owned).collect();
        let (mut body, mut said) = (response.into_body(), Vec::new());
        while let Some(frame) = body.frame().await {
            said.extend_from_slice(frame.map_err(io::Error::other)?.data_ref().map_or(&[], |data| data));
            // a UTF-16 unit is three bytes at most
            if said.len() > 3 * MAX_ANSWER {
                break;
            }
        }
        let said = String::from_utf8_lossy(&said);
        if text::len(&said) > MAX_ANSWER {
            return Err(io::Error::other("the answer is too long"));
        }
        let body = match js::parse(&said) {
            Some(Value::Object(body)) => body,
            _ => Map::new(),
        };
        Ok(Answer { status, body, cookies })
    };
    // the connection is driven here, not on a task of its own, so that it ends with this call
    let mut answered = pin!(answered);
    let mut connection = pin!(connection);
    let mut closed = false;
    loop {
        tokio::select! {
            biased;
            answer = &mut answered => return answer,
            _ = &mut connection, if !closed => closed = true,
        }
    }
}

/// The host of a machine's address.
pub(super) fn hostname(address: &str) -> Option<String> {
    Url::parse(address).ok()?.host_str().map(str::to_owned)
}

/// A POST to a machine, as its /link page would make it. An error when nothing answers, in time or in full.
pub async fn post(dial: &dyn Dial, address: &str, path: &str, body: Option<&Value>, cookie: Option<&Secret>, timeout: Duration) -> io::Result<Answer> {
    tokio::time::timeout(timeout, exchange(dial, address, path, body, cookie)).await?
}

fn refusal(address: &str, answer: &Answer) -> String {
    let words = &st().machines;
    if answer.status == 404 {
        return words.closed.to_owned();
    }
    match answer.body.get("reason").and_then(Value::as_str) {
        Some("refused") => words.refused.to_owned(),
        Some("expired") => words.expired.to_owned(),
        Some("cancelled") => words.cancelled.to_owned(),
        Some("full") => words.no_room.to_owned(),
        _ => (words.unreachable)(address),
    }
}

pub struct PairOptions<'a> {
    /// what the machine printed, as pasted
    pub link: &'a str,
    /// the name this computer gives itself, shown on the machine
    pub name: &'a str,
    /// told the 6 digits the machine shows too, once it asked its user
    pub on_code: &'a dyn Fn(&str),
    pub dial: &'a dyn Dial,
    /// how often the machine is asked whether its user answered
    pub poll: Duration,
}

pub struct Machines {
    file: PathBuf,
    /// never borrowed over an await
    machines: RefCell<Vec<Machine>>,
}

impl Machines {
    pub fn new(file: PathBuf) -> Self {
        let listed = |stored: &Value| stored.get("machines").is_some_and(Value::is_array);
        let raw = read_stored_json(&file, listed, |message| eprintln!("Atrium: {message}"));
        let stored = raw.as_ref().and_then(|raw| raw["machines"].as_array());
        let machines = stored.into_iter().flatten().filter_map(stored_machine).take(MAX_MACHINES).collect();
        Self { file, machines: RefCell::new(machines) }
    }

    pub fn list(&self) -> Vec<Machine> {
        self.machines.borrow().clone()
    }

    pub fn get(&self, id: &str) -> Option<Machine> {
        self.machines.borrow().iter().find(|each| each.id == id).cloned()
    }

    /// Changes the machine of that id, then saves when `change` says it did something.
    fn change(&self, id: &str, change: impl FnOnce(&mut Machine) -> bool) -> io::Result<bool> {
        let changed = self.machines.borrow_mut().iter_mut().find(|each| each.id == id).is_some_and(change);
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    pub fn rename(&self, id: &str, name: &str) -> io::Result<bool> {
        let Some(name) = device_name(&name.into()) else { return Ok(false) };
        self.change(id, |machine| {
            machine.name = name;
            true
        })
    }

    pub fn remove(&self, id: &str) -> io::Result<bool> {
        let before = self.machines.borrow().len();
        self.machines.borrow_mut().retain(|each| each.id != id);
        if self.machines.borrow().len() == before {
            return Ok(false);
        }
        self.save()?;
        Ok(true)
    }

    /// The machine no longer knows this computer: its cookie and key go.
    pub fn revoke(&self, id: &str) -> io::Result<()> {
        self.change(id, |machine| {
            machine.key = None;
            machine.cookie.take().is_some()
        })?;
        Ok(())
    }

    /// Links the machine that printed `link`: a key made here, the request its user is asked about (the same 6 digits on
    /// both sides), then its cookie once they said yes. An error is what to tell the user. Dropping this stops it.
    pub async fn pair(&self, options: PairOptions<'_>) -> Result<Machine, String> {
        let PairOptions { link, name, on_code, dial, poll } = options;
        let offer = parse_offer_link(link).ok_or_else(|| st().machines.address.to_owned())?;
        self.assert_room()?;
        let (address, code) = (offer.address.as_str(), offer.code.expose());
        let key = PrivateKey::new();
        let nonce = BASE64URL.encode(random::<16>());
        let ask = async |path: &str, body: Value| post(dial, address, path, Some(&body), None, ANSWER).await.map_err(|_| (st().machines.unreachable)(address));

        let asked = ask("/link/computer", json!({ "id": offer.id, "code": code, "nonce": nonce, "name": name, "publicKey": key.public() })).await?;
        let request_id = asked.body.get("requestId").and_then(Value::as_str).filter(|_| asked.status == 200);
        let Some(request_id) = request_id else { return Err(refusal(address, &asked)) };
        on_code(&verification_code(code, &nonce));

        // as long as the machine keeps the request: the offer's life, then the time to claim once approved
        let until = now_ms() + OFFER_TTL_MS as i64 + 60_000;
        while now_ms() < until {
            tokio::time::sleep(poll).await;
            let claim = ask("/link/claim", json!({ "requestId": request_id, "code": code })).await?;
            let cookie = claim.cookies.iter().find_map(|each| {
                let mut parts = each.split(';').next()?.split('=');
                (parts.next()? == DEVICE_COOKIE).then(|| parts.next()).flatten()
            });
            match cookie.filter(|cookie| claim.status == 200 && is_cookie(cookie)) {
                Some(cookie) => return self.add(address, Secret::from(cookie.to_owned()), key),
                // 202: the user has not answered yet; 429: asked too often
                None if matches!(claim.status, 202 | 429) => {}
                None => return Err(refusal(address, &claim)),
            }
        }
        Err(st().machines.expired.to_owned())
    }

    fn assert_room(&self) -> Result<(), String> {
        let linked = self.machines.borrow().iter().filter(|each| each.cookie.is_some()).count();
        if linked >= MAX_MACHINES { Err(st().machines.full.to_owned()) } else { Ok(()) }
    }

    /// A machine just linked; it takes the place of one that no longer knows this computer.
    fn add(&self, address: &str, cookie: Secret, key: PrivateKey) -> Result<Machine, String> {
        self.assert_room()?;
        const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let mut id = String::new();
        while id.len() < 8 {
            // above the last whole turn of the alphabet, a byte would favour its first letters
            let byte = usize::from(random::<1>()[0]);
            if byte < 256 - 256 % ALPHABET.len() {
                id.push(char::from(ALPHABET[byte % ALPHABET.len()]));
            }
        }
        let first = hostname(address).and_then(|host| device_name(&host.split('.').next()?.into()));
        let machine = Machine { id, name: first.unwrap_or_else(|| address.to_owned()), address: address.to_owned(), cookie: Some(cookie), key: Some(key), rest: Map::new() };
        {
            let mut machines = self.machines.borrow_mut();
            machines.retain(|each| each.cookie.is_some());
            machines.push(machine.clone());
        }
        self.save().map_err(|error| error.to_string())?;
        Ok(machine)
    }

    fn save(&self) -> io::Result<()> {
        let saved = json!({ "machines": *self.machines.borrow() });
        write_whole(&self.file, &format!("{}\n", js::stringify_pretty(&saved)))
    }
}
