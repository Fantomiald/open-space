//! server/devices.ts: the devices linked to this computer (a phone or another computer, through `tailscale serve`), each
//! with a token of its own, of which only the hash is kept, and the public half of a key its browser keeps (WebCrypto
//! P-256, not extractable). The token rides in a cookie; before each WebSocket the browser also signs a nonce the server
//! just gave it, so a copied cookie is not enough. Linking goes through an offer the desktop shows as a QR code (2 min,
//! single use), a request the phone makes on it with a nonce of its own, and the desktop's yes after both screens showed
//! the same 6 digits. Offers, requests and nonces live in memory; the devices in OFFICE_DIR/devices.json (0600).

use std::cell::RefCell;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD as BASE64URL};
use p256::PublicKey;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use shared::accounts::devices::{DEVICE_IDLE_MS, DEVICE_KINDS, DEVICE_VIAS, MAX_DEVICES, OFFER_TTL_MS, device_name, verification_code};
use shared::types::{DeviceInfo, DeviceKind, DeviceVia, Num, PairingRequest, Secret};

use crate::base::json;
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::devices::push::apns::{ApnsRegistration, is_apns_registration, parse_activity_token, parse_apns_registration};
use crate::devices::push::glance_sender::GlanceTarget;
use crate::devices::push::sender::PushTarget;
use crate::devices::push::web::{Subscription, is_push_subscription};
use crate::web::security::{create_secret, secrets_match};

/// How long a nonce given before a WebSocket may be signed and used, once.
pub const CHALLENGE_TTL_MS: i64 = 30_000;
/// Once the desktop said yes, the phone has this long to take its token (it asks every 1.5 s).
const CLAIM_GRACE_MS: i64 = 60_000;
/// Nonces waiting per device: a page that reconnects in a loop never piles them up.
const MAX_CHALLENGES: usize = 8;
/// Wrong tries on an open offer before it is cancelled: the phone reads the code from the QR, a wrong one is someone else's.
pub const MAX_LINK_MISSES: u32 = 5;
/// How often the phone holding a request may ask for its token (it asks every 1.5 s).
const CLAIMS_PER_MINUTE: usize = 120;
/// A device's connections are written to the file once a minute at most.
pub const TOUCH_WRITE_MS: i64 = 60_000;

/// As Node reads base64url: the bits left over by the last character do not matter.
const LENIENT: GeneralPurpose =
    GeneralPurpose::new(&alphabet::URL_SAFE, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));

/// Exactly `length` characters of base64url.
fn drawn(text: &str, length: usize) -> bool {
    text.len() == length && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// 9 random bytes, 12 characters of base64url.
fn new_id() -> String {
    let mut bytes = [0; 9];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    BASE64URL.encode(bytes)
}

fn hash(token: &str) -> String {
    digest(&SHA256, token.as_bytes()).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The public half of a device's key, as its browser exported it (JWK).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceKey {
    kty: String,
    crv: String,
    x: String,
    y: String,
    /// what another version wrote beside them
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl DeviceKey {
    /// The point as SEC1 writes it, uncompressed.
    fn point(&self) -> Option<Vec<u8>> {
        Some([vec![4], LENIENT.decode(&self.x).ok()?, LENIENT.decode(&self.y).ok()?].concat())
    }
}

/// A P-256 public key in JWK, rebuilt from its coordinates only; None unless it is a point of the curve.
pub fn parse_device_key(raw: &Value) -> Option<DeviceKey> {
    let text = |name: &str| raw.get(name)?.as_str();
    let (x, y) = (text("x")?, text("y")?);
    if text("kty")? != "EC" || text("crv")? != "P-256" || !drawn(x, 43) || !drawn(y, 43) {
        return None;
    }
    let key = DeviceKey { kty: "EC".to_owned(), crv: "P-256".to_owned(), x: x.to_owned(), y: y.to_owned(), rest: Map::new() };
    PublicKey::from_sec1_bytes(&key.point()?).ok()?;
    Some(key)
}

/// POST /link: the offer scanned (`id`, `code`), the phone's nonce, the name it gives itself and its public key.
#[derive(Debug)]
pub struct LinkInput {
    id: String,
    code: Secret,
    nonce: String,
    name: String,
    public_key: DeviceKey,
}

/// An object of exactly `fields` fields.
fn exactly(raw: &Value, fields: usize) -> Option<&Map<String, Value>> {
    raw.as_object().filter(|raw| raw.len() == fields)
}

fn field<'a>(raw: &'a Map<String, Value>, name: &str, valid: impl Fn(&str) -> bool) -> Option<&'a str> {
    raw.get(name)?.as_str().filter(|text| valid(text))
}

pub fn parse_link_input(raw: &Value) -> Option<LinkInput> {
    let raw = exactly(raw, 5)?;
    let phone_nonce = |text: &str| (22..=86).any(|length| drawn(text, length));
    Some(LinkInput {
        id: field(raw, "id", |text| drawn(text, 12))?.to_owned(),
        code: field(raw, "code", |text| drawn(text, 43))?.to_owned().into(),
        nonce: field(raw, "nonce", phone_nonce)?.to_owned(),
        name: device_name(raw.get("name")?)?,
        public_key: parse_device_key(raw.get("publicKey")?)?,
    })
}

/// POST /link/tailscale: the name and key of a device of the computer's own Tailscale account.
pub fn parse_trusted_input(raw: &Value) -> Option<(String, DeviceKey)> {
    let raw = exactly(raw, 2)?;
    Some((device_name(raw.get("name")?)?, parse_device_key(raw.get("publicKey")?)?))
}

/// POST /link/claim: the request the phone made, and the offer's code again.
pub fn parse_claim_input(raw: &Value) -> Option<(String, Secret)> {
    let raw = exactly(raw, 2)?;
    let secret = |name| field(raw, name, |text| drawn(text, 43)).map(str::to_owned);
    Some((secret("requestId")?, secret("code")?.into()))
}

/// What became of a request on the open offer. `Closed`: no offer open, it counted for nothing; `Cancelled`: the offer
/// is gone (a second request, or too many wrong tries) and the desktop is told.
#[derive(Debug)]
pub enum Link {
    Requested { request_id: String, name: String },
    Cancelled,
    Refused,
    Closed,
}

/// What a phone asking for its token is told. `Busy`: it asks too often.
#[derive(Debug)]
pub enum Claim {
    Pending,
    /// `cookie`: what the device cookie holds
    Linked {
        cookie: Secret,
        device: DeviceInfo,
    },
    Refused,
    Expired,
    Cancelled,
    Full,
    Busy,
}

/// An offer, as its maker gets it.
#[derive(Debug)]
pub struct NewOffer {
    pub id: String,
    pub code: Secret,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Status {
    Pending,
    Approved,
    Refused,
    Cancelled,
}

struct Request {
    id: String,
    name: String,
    public_key: DeviceKey,
    /// the 6 digits both screens show
    code: String,
    status: Status,
    expires_at: i64,
    polls: RateLimit,
}

/// `via`: the access the QR code leads to, the only one its requests and claims are taken from. `kind`: what it links, a
/// request for the other kind finds no offer. `misses`: the wrong tries on it (a wrong code, a malformed body); at
/// MAX_LINK_MISSES the offer is cancelled.
struct Offer {
    id: String,
    code: Secret,
    via: DeviceVia,
    kind: DeviceKind,
    expires_at: i64,
    burned: bool,
    misses: u32,
    request: Option<Request>,
}

impl Offer {
    /// Its request's time once it has one, else its own.
    fn until(&self) -> i64 {
        self.request.as_ref().map_or(self.expires_at, |request| request.expires_at)
    }
}

/// What the desktop is shown of the pairing under way (PairingState without its address).
#[derive(Debug, Clone, PartialEq)]
pub struct Pairing {
    pub offer_id: String,
    pub code: Secret,
    pub via: DeviceVia,
    pub kind: DeviceKind,
    pub expires_at: i64,
    pub request: Option<PairingRequest>,
}

/// The address an offer is given at (the QR code, or what is pasted on the other computer): each kind has its page.
pub fn offer_url(address: &str, kind: &DeviceKind, offer_id: &str, code: &str) -> Secret {
    let page = if *kind == DeviceKind::Computer { "computer" } else { "link" };
    format!("{address}/{page}#{offer_id}.{code}").into()
}

/// A device as devices.json keeps it. `push`: its subscription to notifications, one at most; `apns`: the native app's
/// token for Apple's push service instead; `activity`: the token of that app's running Live Activity.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Device {
    id: String,
    name: String,
    via: DeviceVia,
    token_hash: String,
    public_key: DeviceKey,
    created_at: Num,
    last_seen_at: Num,
    last_address: String,
    scope: DeviceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    push: Option<Subscription>,
    #[serde(skip_serializing_if = "Option::is_none")]
    apns: Option<ApnsRegistration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    activity: Option<Secret>,
    /// what another version wrote of it
    #[serde(flatten)]
    rest: Map<String, Value>,
}

impl Device {
    fn info(&self) -> DeviceInfo {
        DeviceInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            kind: self.scope.clone(),
            via: self.via.clone(),
            created_at: self.created_at,
            last_seen_at: self.last_seen_at,
            last_address: self.last_address.clone(),
            notifications: self.push.is_some() || self.apns.is_some(),
        }
    }

    /// A device of the file, None when it is not one. A subscription or a token that no longer checks out is dropped
    /// alone: the device stays linked.
    fn stored(raw: &Value) -> Option<Self> {
        let mut rest = raw.as_object()?.clone();
        let text = |raw: &mut Map<String, Value>, name: &str| raw.remove(name)?.as_str().map(str::to_owned);
        let number = |raw: &mut Map<String, Value>, name: &str| raw.remove(name)?.as_f64().map(Num);
        let id = text(&mut rest, "id").filter(|id| drawn(id, 12))?;
        let name = rest.remove("name").filter(|name| device_name(name).as_deref() == name.as_str())?.as_str()?.to_owned();
        let token_hash = text(&mut rest, "tokenHash").filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))?;
        let raw_key = rest.remove("publicKey")?;
        parse_device_key(&raw_key)?;
        let public_key = serde_json::from_value(raw_key).ok()?;
        let scope = DeviceKind::from(text(&mut rest, "scope")?.as_str());
        // a device linked before `via` existed came through Tailscale
        let via = rest.remove("via").map_or(Some(DeviceVia::Tailscale), |via| via.as_str().map(DeviceVia::from))?;
        if !DEVICE_KINDS.contains(&scope) || !DEVICE_VIAS.contains(&via) {
            return None;
        }
        let push = rest.remove("push").filter(is_push_subscription).and_then(|push| {
            let part = |name: &str| Some(Secret::from(push[name].as_str()?.to_owned()));
            Some(Subscription { endpoint: part("endpoint")?, p256dh: part("p256dh")?, auth: part("auth")? })
        });
        let apns = rest.remove("apns").filter(is_apns_registration).and_then(|apns| parse_apns_registration(&apns));
        let activity = rest.remove("activity").and_then(|activity| parse_activity_token(&activity));
        let created_at = number(&mut rest, "createdAt")?;
        let last_seen_at = number(&mut rest, "lastSeenAt")?;
        let last_address = text(&mut rest, "lastAddress")?;
        Some(Self { id, name, via, token_hash, public_key, created_at, last_seen_at, last_address, scope, push, apns, activity, rest })
    }
}

struct Challenge {
    nonce: String,
    expires_at: i64,
}

#[derive(Default)]
struct State {
    devices: Vec<Device>,
    /// one pairing at a time: a new offer replaces the one before
    offer: Option<Offer>,
    challenges: HashMap<String, Vec<Challenge>>,
    /// when each device's last connection was written to the file (touch writes once a minute at most)
    written: HashMap<String, i64>,
}

impl State {
    fn device(&mut self, device_id: &str) -> Option<&mut Device> {
        self.devices.iter_mut().find(|device| device.id == device_id)
    }

    /// The offer while it holds; an expired one stays until replaced, so that the phone learns it expired (claim).
    fn live_offer(&mut self, now: i64) -> Option<&mut Offer> {
        self.offer.as_mut().filter(|offer| offer.until() >= now)
    }

    fn open_challenges(&mut self, device_id: &str, now: i64) -> &mut Vec<Challenge> {
        let kept = self.challenges.entry(device_id.to_owned()).or_default();
        kept.retain(|challenge| challenge.expires_at >= now);
        kept
    }

    /// The offer cancelled: its request, or the offer itself when nobody asked yet.
    fn cancel_offer(&mut self) {
        match self.offer.as_mut().and_then(|offer| offer.request.as_mut()) {
            Some(request) => request.status = Status::Cancelled,
            None => self.offer = None,
        }
    }
}

type OnForget = Box<dyn Fn(&[DeviceInfo])>;

pub struct Devices {
    file: Option<PathBuf>,
    now: Rc<dyn Fn() -> i64>,
    /// devices just unlinked for being idle, whose connections are to be closed as on a revocation
    on_forget: OnForget,
    state: RefCell<State>,
}

impl Devices {
    /// `file`: devices.json, left out by the tests. `now`: ms since 1970.
    pub fn new(file: Option<PathBuf>, now: impl Fn() -> i64 + 'static, on_forget: impl Fn(&[DeviceInfo]) + 'static) -> Self {
        let raw = file.as_deref().and_then(|file| read_stored_json(file, |stored| stored["devices"].is_array(), |message| eprintln!("Atrium: {message}")));
        let devices = raw.as_ref().and_then(|raw| raw["devices"].as_array()).into_iter().flatten().filter_map(Device::stored).take(MAX_DEVICES).collect();
        Self { file, now: Rc::new(now), on_forget: Box::new(on_forget), state: RefCell::new(State { devices, ..State::default() }) }
    }

    pub fn list(&self) -> Vec<DeviceInfo> {
        self.forget_idle();
        self.state.borrow().devices.iter().map(Device::info).collect()
    }

    /// Whether a linked device is another computer, not a phone.
    pub fn computer(&self, device_id: &str) -> bool {
        self.forget_idle();
        self.state.borrow().devices.iter().any(|device| device.id == device_id && device.scope == DeviceKind::Computer)
    }

    /// A new offer for the QR code, leading to one access; None when MAX_DEVICES are linked already.
    pub fn create_offer(&self, via: DeviceVia, kind: DeviceKind) -> Option<NewOffer> {
        self.forget_idle();
        let mut state = self.state.borrow_mut();
        if state.devices.len() >= MAX_DEVICES {
            return None;
        }
        let (id, code, expires_at) = (new_id(), create_secret(), (self.now)() + OFFER_TTL_MS as i64);
        state.offer = Some(Offer { id: id.clone(), code: code.clone(), via, kind, expires_at, burned: false, misses: 0, request: None });
        Some(NewOffer { id, code, expires_at })
    }

    pub fn cancel_offer(&self) {
        self.state.borrow_mut().offer = None;
    }

    /// The pairing to show: none once it expired, was refused or cancelled.
    pub fn pairing(&self) -> Option<Pairing> {
        let mut state = self.state.borrow_mut();
        let offer = state.live_offer((self.now)())?;
        let request = match &offer.request {
            Some(request) if !matches!(request.status, Status::Pending | Status::Approved) => return None,
            request => request.as_ref().map(|request| PairingRequest {
                id: request.id.clone(),
                name: request.name.clone(),
                code: request.code.clone(),
                approved: request.status == Status::Approved,
            }),
        };
        Some(Pairing { offer_id: offer.id.clone(), code: offer.code.clone(), via: offer.via.clone(), kind: offer.kind.clone(), expires_at: offer.until(), request })
    }

    /// Whether an offer is open (shown, or its request waiting), through this access and for this kind of device: without
    /// one, /link and /link/computer answer at once and count nothing (an offer for the other one is none here).
    pub fn offer_open(&self, via: &DeviceVia, kind: &DeviceKind) -> bool {
        self.state.borrow_mut().live_offer((self.now)()).is_some_and(|offer| {
            offer.via == *via && offer.kind == *kind && offer.request.as_ref().is_none_or(|request| matches!(request.status, Status::Pending | Status::Approved))
        })
    }

    /// A phone's request on the offer it scanned (None: a body that is not one): the offer is burned by the first one. A
    /// second one cancels both (someone else holds the QR code), and so do MAX_LINK_MISSES wrong tries: the desktop is
    /// told, nothing is linked. A stranger can thus cancel the offer open, never keep the next one from working.
    pub fn link(&self, input: Option<LinkInput>, via: &DeviceVia, kind: &DeviceKind) -> Link {
        if !self.offer_open(via, kind) {
            return Link::Closed;
        }
        let mut state = self.state.borrow_mut();
        let Some(offer) = state.offer.as_mut() else { return Link::Closed };
        let Some(input) = input.filter(|input| offer.id == input.id && secrets_match(offer.code.expose(), Some(input.code.expose()))) else {
            offer.misses += 1;
            if offer.misses < MAX_LINK_MISSES {
                return Link::Refused;
            }
            state.cancel_offer();
            return Link::Cancelled;
        };
        if offer.burned {
            state.cancel_offer();
            return Link::Cancelled;
        }
        offer.burned = true;
        let request = Request {
            id: create_secret().expose().to_owned(),
            code: verification_code(offer.code.expose(), &input.nonce),
            name: input.name,
            public_key: input.public_key,
            status: Status::Pending,
            expires_at: offer.expires_at,
            polls: RateLimit::new(CLAIMS_PER_MINUTE, 60_000, self.now.clone()),
        };
        let requested = Link::Requested { request_id: request.id.clone(), name: request.name.clone() };
        offer.request = Some(request);
        requested
    }

    /// The desktop's answer to the request shown; the device's name, or None when there is no such request (any more).
    pub fn decide(&self, request_id: &str, allow: bool) -> Option<String> {
        let now = (self.now)();
        let mut state = self.state.borrow_mut();
        let request = state.live_offer(now)?.request.as_mut()?;
        if request.status != Status::Pending || !secrets_match(&request.id, Some(request_id)) {
            return None;
        }
        request.status = if allow { Status::Approved } else { Status::Refused };
        if allow {
            request.expires_at = now + CLAIM_GRACE_MS;
        }
        Some(request.name.clone())
    }

    /// The phone asking for its token, through the access its offer leads to: it waits for the desktop, then gets it
    /// once, and comes in that way only. An error: the device could not be saved, so it is not linked.
    pub fn claim(&self, request_id: &str, code: &str, via: &DeviceVia) -> io::Result<Claim> {
        let (name, public_key, scope) = {
            let mut state = self.state.borrow_mut();
            let Some(offer) = state.offer.as_mut() else { return Ok(Claim::Refused) };
            let Some(request) =
                offer.request.as_mut().filter(|request| offer.via == *via && secrets_match(&request.id, Some(request_id)) && secrets_match(offer.code.expose(), Some(code)))
            else {
                return Ok(Claim::Refused);
            };
            if request.expires_at < (self.now)() {
                state.offer = None;
                return Ok(Claim::Expired);
            }
            if !request.polls.take() {
                return Ok(Claim::Busy);
            }
            match request.status {
                Status::Pending => return Ok(Claim::Pending),
                Status::Refused => return Ok(Claim::Refused),
                Status::Cancelled => return Ok(Claim::Cancelled),
                Status::Approved => {}
            }
            let taken = (request.name.clone(), request.public_key.clone(), offer.kind.clone());
            state.offer = None;
            taken
        };
        self.add(name, public_key, via.clone(), scope)
    }

    /// A device of the computer's own Tailscale account, linked without an offer (Preferences.tailscaleTrust): a phone,
    /// never a computer.
    pub fn link_trusted(&self, name: String, public_key: DeviceKey, via: DeviceVia) -> io::Result<Claim> {
        self.add(name, public_key, via, DeviceKind::Mobile)
    }

    fn add(&self, name: String, public_key: DeviceKey, via: DeviceVia, scope: DeviceKind) -> io::Result<Claim> {
        self.forget_idle();
        let mut state = self.state.borrow_mut();
        if state.devices.len() >= MAX_DEVICES {
            return Ok(Claim::Full);
        }
        let token = create_secret();
        let at = Num((self.now)() as f64);
        let device = Device {
            id: new_id(),
            name,
            via,
            token_hash: hash(token.expose()),
            public_key,
            created_at: at,
            last_seen_at: at,
            last_address: String::new(),
            scope,
            push: None,
            apns: None,
            activity: None,
            rest: Map::new(),
        };
        let linked = Claim::Linked { cookie: format!("{}.{}", device.id, token.expose()).into(), device: device.info() };
        state.devices.push(device);
        // a device that never got its token takes no place
        self.save(&state.devices).inspect_err(|_| drop(state.devices.pop()))?;
        Ok(linked)
    }

    /// The device a device cookie is for, while its token matches and it was used within DEVICE_IDLE_MS, and only when it
    /// comes the way it was linked (`via`: its cookie belongs to that address anyway).
    pub fn authenticate(&self, cookie: &str, via: &DeviceVia) -> Option<DeviceInfo> {
        let (id, token) = cookie.split_once('.')?;
        if !drawn(id, 12) || !drawn(token, 43) {
            return None;
        }
        self.forget_idle();
        let mut state = self.state.borrow_mut();
        state.device(id).filter(|device| device.via == *via && secrets_match(&device.token_hash, Some(&hash(token)))).map(|device| device.info())
    }

    /// A nonce for the device to sign before it opens a WebSocket: single use, for CHALLENGE_TTL_MS.
    pub fn challenge(&self, device_id: &str) -> String {
        let nonce = create_secret().expose().to_owned();
        let now = (self.now)();
        let mut state = self.state.borrow_mut();
        let kept = state.open_challenges(device_id, now);
        kept.push(Challenge { nonce: nonce.clone(), expires_at: now + CHALLENGE_TTL_MS });
        kept.drain(..kept.len().saturating_sub(MAX_CHALLENGES));
        nonce
    }

    /// Whether `proof` ("<nonce>.<signature>") is a nonce given to this device, still fresh, signed by its key. The nonce
    /// is used up either way.
    pub fn proof_valid(&self, device_id: &str, proof: Option<&str>) -> bool {
        let Some((nonce, signature)) = proof.and_then(|proof| proof.split_once('.')) else { return false };
        if !drawn(nonce, 43) || !drawn(signature, 86) {
            return false;
        }
        // a device idle too long is unlinked here too, whether or not anything swept it before
        self.forget_idle();
        let mut state = self.state.borrow_mut();
        let Some(point) = state.device(device_id).and_then(|device| device.public_key.point()) else { return false };
        let kept = state.open_challenges(device_id, (self.now)());
        let Some(at) = kept.iter().position(|challenge| secrets_match(&challenge.nonce, Some(nonce))) else { return false };
        kept.remove(at);
        LENIENT.decode(signature).is_ok_and(|signature| UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point).verify(nonce.as_bytes(), &signature).is_ok())
    }

    /// A device connected or spoke (from `address`): its idle time starts again. True the first time it connects. Written
    /// to the file once a minute at most per device (the first time at once); a write that fails is logged: it must not
    /// cost the connection.
    pub fn touch(&self, device_id: &str, address: &str) -> bool {
        let now = (self.now)();
        let mut state = self.state.borrow_mut();
        let Some(device) = state.device(device_id) else { return false };
        let first = device.last_address.is_empty();
        device.last_seen_at = Num(now as f64);
        address.clone_into(&mut device.last_address);
        if !first && state.written.get(device_id).is_some_and(|written| now - written < TOUCH_WRITE_MS) {
            return first;
        }
        state.written.insert(device_id.to_owned(), now);
        self.save_or_log(&state.devices);
        first
    }

    /// Changes a device and saves; false for an unknown one, or when `change` says it takes none. An error: the change
    /// holds until the server stops, but the file does not have it.
    fn change(&self, device_id: &str, change: impl FnOnce(&mut Device) -> bool) -> io::Result<bool> {
        let mut state = self.state.borrow_mut();
        if !state.device(device_id).is_some_and(change) {
            return Ok(false);
        }
        self.save(&state.devices)?;
        Ok(true)
    }

    pub fn rename(&self, device_id: &str, raw: &str) -> io::Result<bool> {
        let Some(name) = device_name(&Value::from(raw)) else { return Ok(false) };
        self.change(device_id, |device| {
            device.name = name;
            true
        })
    }

    /// A device's subscription to notifications, replacing the one before (None: none any more); false for an unknown
    /// device. Another device holding the same one (the same browser, linked again) loses it: one notification, not two.
    pub fn set_push(&self, device_id: &str, subscription: Option<Subscription>) -> io::Result<bool> {
        let mut state = self.state.borrow_mut();
        if state.device(device_id).is_none() {
            return Ok(false);
        }
        for device in &mut state.devices {
            if device.id == device_id {
                device.push.clone_from(&subscription);
            } else if subscription.as_ref().is_some_and(|new| device.push.as_ref().is_some_and(|held| held.endpoint == new.endpoint)) {
                device.push = None;
            }
        }
        self.save(&state.devices)?;
        Ok(true)
    }

    /// The native app's APNs token for this device, replacing the one before (None: none any more); false for an unknown
    /// device. Another device holding the same token (the same app, linked again) loses it.
    pub fn set_apns(&self, device_id: &str, registration: Option<ApnsRegistration>) -> io::Result<bool> {
        let mut state = self.state.borrow_mut();
        if state.device(device_id).is_none() {
            return Ok(false);
        }
        for device in &mut state.devices {
            if device.id == device_id {
                if registration.is_none() {
                    device.activity = None;
                }
                device.apns.clone_from(&registration);
            } else if registration.as_ref().is_some_and(|new| device.apns.as_ref().is_some_and(|held| held.token == new.token)) {
                device.apns = None;
            }
        }
        self.save(&state.devices)?;
        Ok(true)
    }

    /// Apple no longer knows this token: it goes, unless the device registered anew meanwhile.
    pub fn drop_apns(&self, device_id: &str, token: &str) {
        let held = self.state.borrow_mut().device(device_id).and_then(|device| device.apns.as_ref()).is_some_and(|apns| apns.token.expose() == token);
        if held && let Err(error) = self.set_apns(device_id, None) {
            eprintln!("Atrium: cannot write the devices file ({error})");
        }
    }

    /// The token of the Live Activity this device's app runs, None once it runs none; false for a device without an APNs
    /// token.
    pub fn set_activity(&self, device_id: &str, token: Option<Secret>) -> io::Result<bool> {
        let mut state = self.state.borrow_mut();
        let Some(device) = state.device(device_id).filter(|device| device.apns.is_some()) else { return Ok(false) };
        if device.activity != token {
            device.activity = token;
            self.save(&state.devices)?;
        }
        Ok(true)
    }

    /// This Live Activity is over: its token goes, unless the app started another meanwhile.
    pub fn drop_activity(&self, device_id: &str, token: &str) {
        let held = self.state.borrow_mut().device(device_id).and_then(|device| device.activity.as_ref()).is_some_and(|activity| activity.expose() == token);
        if held && let Err(error) = self.set_activity(device_id, None) {
            eprintln!("Atrium: cannot write the devices file ({error})");
        }
    }

    /// The devices with an APNs token now (an idle one is unlinked first, and its token with it).
    pub fn apns_targets(&self) -> Vec<GlanceTarget> {
        self.forget_idle();
        let state = self.state.borrow();
        let targets =
            state.devices.iter().filter_map(|device| Some(GlanceTarget { device_id: device.id.clone(), registration: device.apns.clone()?, activity: device.activity.clone() }));
        targets.collect()
    }

    /// Whether the server holds this device's subscription or its APNs token.
    pub fn push_on(&self, device_id: &str) -> bool {
        self.state.borrow().devices.iter().any(|device| device.id == device_id && (device.push.is_some() || device.apns.is_some()))
    }

    /// The push service no longer knows this subscription: it goes, unless the device subscribed anew meanwhile.
    pub fn drop_push(&self, device_id: &str, endpoint: &str) {
        let held = self.state.borrow_mut().device(device_id).and_then(|device| device.push.as_ref()).is_some_and(|push| push.endpoint.expose() == endpoint);
        if held && let Err(error) = self.set_push(device_id, None) {
            eprintln!("Atrium: cannot write the devices file ({error})");
        }
    }

    /// The devices subscribed to notifications now (an idle one is unlinked first, and its subscription with it).
    pub fn push_targets(&self) -> Vec<PushTarget> {
        self.forget_idle();
        let state = self.state.borrow();
        state.devices.iter().filter_map(|device| Some(PushTarget { device_id: device.id.clone(), subscription: device.push.clone()? })).collect()
    }

    /// Unlinks a device (its token stops working at once); it, or None when unknown, to have its connections closed,
    /// and whether the file has it: handed over even when it could not be written.
    pub fn revoke(&self, device_id: &str) -> (Option<DeviceInfo>, io::Result<()>) {
        let mut state = self.state.borrow_mut();
        let Some(at) = state.devices.iter().position(|device| device.id == device_id) else { return (None, Ok(())) };
        let gone = state.devices.remove(at);
        state.challenges.remove(device_id);
        (Some(gone.info()), self.save(&state.devices))
    }

    /// As `revoke`, for every device.
    pub fn revoke_all(&self) -> (Vec<DeviceInfo>, io::Result<()>) {
        let mut state = self.state.borrow_mut();
        let gone: Vec<DeviceInfo> = state.devices.drain(..).map(|device| device.info()).collect();
        state.challenges.clear();
        let saved = if gone.is_empty() { Ok(()) } else { self.save(&state.devices) };
        (gone, saved)
    }

    /// Unlinks the devices idle DEVICE_IDLE_MS, and has their connections closed (`on_forget`) as on a revocation.
    fn forget_idle(&self) {
        let now = (self.now)() as f64;
        let gone = {
            let mut state = self.state.borrow_mut();
            let (kept, gone): (Vec<Device>, Vec<Device>) = std::mem::take(&mut state.devices).into_iter().partition(|device| now - device.last_seen_at.0 <= DEVICE_IDLE_MS);
            state.devices = kept;
            if gone.is_empty() {
                return;
            }
            for device in &gone {
                state.challenges.remove(&device.id);
                state.written.remove(&device.id);
            }
            self.save_or_log(&state.devices);
            gone.iter().map(Device::info).collect::<Vec<_>>()
        };
        // nothing is held here: closing their connections may ask the devices again
        (self.on_forget)(&gone);
    }

    fn save(&self, devices: &[Device]) -> io::Result<()> {
        #[derive(Serialize)]
        struct Stored<'a> {
            devices: &'a [Device],
        }
        let Some(file) = &self.file else { return Ok(()) };
        write_whole(file, &format!("{}\n", json::stringify_pretty(&Stored { devices })))
    }

    fn save_or_log(&self, devices: &[Device]) {
        if let Err(error) = self.save(devices) {
            eprintln!("Atrium: cannot write the devices file ({error})");
        }
    }
}

/// At most `max` calls per `window_ms` (a request's claims: every phone comes in from 127.0.0.1 through Tailscale, so not
/// per address).
pub struct RateLimit {
    max: usize,
    window_ms: i64,
    now: Rc<dyn Fn() -> i64>,
    times: Vec<i64>,
}

impl RateLimit {
    pub fn new(max: usize, window_ms: i64, now: Rc<dyn Fn() -> i64>) -> Self {
        Self { max, window_ms, now, times: Vec::new() }
    }

    pub fn take(&mut self) -> bool {
        let now = (self.now)();
        self.times.retain(|at| now - at < self.window_ms);
        if self.times.len() >= self.max {
            return false;
        }
        self.times.push(now);
        true
    }
}
