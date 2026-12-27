//! Without the sender (sender.rs): Web Push to the linked phones (RFC 8030, 8291, 8292), only once a
//! device subscribed, to the push services of the allowlist (Google, Mozilla, Apple, Microsoft) and nowhere else. The
//! keys (VAPID, P-256) are made on this computer once and kept in OFFICE_DIR/push-vapid.json (0600); no publisher's key,
//! no relay. Each message is encrypted for the phone (aes128gcm): the push service sees a blob and a time. Nothing here
//! logs an endpoint's address beyond its host, nor any key.

use std::{fmt, io, path::Path, time::Duration};

use base64::{
    Engine,
    alphabet::URL_SAFE,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose::URL_SAFE_NO_PAD},
};
use futures_util::future::LocalBoxFuture;
use hkdf::Hkdf;
use p256::{
    PublicKey, SecretKey,
    ecdsa::{Signature, SigningKey, signature::Signer},
    elliptic_curve::sec1::ToSec1Point,
};
use ring::{
    aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use shared::lists::{plain_formats::without_formats, session_names::display_name};
use shared::types::{AttentionKind, PermissionPrompt, PushDetail, PushLabels, PushPayload, Secret, SessionInfo};
use url::Url;

use crate::base::{json::Value, stored_file::write_whole, text};
use crate::i18n::st;
use crate::sessions::activity::cut;

/// The push services a subscription may lead to: exact names, and the domains whose subdomains are theirs.
const PUSH_HOSTS: [&str; 2] = ["fcm.googleapis.com", "updates.push.services.mozilla.com"];
const PUSH_DOMAINS: [&str; 2] = [".push.apple.com", ".notify.windows.com"];
const MAX_ENDPOINT: usize = 2048;
/// RFC 8188: one record of this size at most, which our short messages always fit
const RECORD_SIZE: u32 = 4096;
/// what the plaintext may weigh: one record, less its delimiter and the AES-GCM tag
const MAX_PLAINTEXT: usize = RECORD_SIZE as usize - 17;
/// a JWT for the push service lives 12 h (RFC 8292 allows 24)
const JWT_TTL_S: i64 = 12 * 3600;
/// who runs this application server, as RFC 8292 asks: nobody's address, a mailbox that does not exist
pub const VAPID_SUBJECT: &str = "mailto:open-space@example.com";
/// how long a push service may keep a message for a phone that is off: an old "needs you" is no use after a day
const MESSAGE_TTL_S: u32 = 24 * 3600;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// No notification while a page of this computer is in front and its user touched it this recently.
pub const DESK_ACTIVE_MS: i64 = 2 * 60_000;
const SUMMARY: usize = 120;

/// Base64url as Node reads it: what is left over after the last whole byte is not looked at.
const LENIENT: GeneralPurpose =
    GeneralPurpose::new(&URL_SAFE, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(super) fn b64_json(value: &Value) -> String {
    b64(value.to_string().as_bytes())
}

/// ES256 as a JWT carries it: r and s side by side.
pub(super) fn signed(unsigned: String, key: &SecretKey) -> String {
    let signature: Signature = SigningKey::from(key).sign(unsigned.as_bytes());
    format!("{unsigned}.{}", b64(&signature.to_bytes()))
}

/// The push service's address, when it is one of the allowlist: https, its default port, no user, no fragment.
pub fn push_endpoint(raw: &str) -> Option<Url> {
    if text::len(raw) > MAX_ENDPOINT {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let plain = url.scheme() == "https" && url.username().is_empty() && url.password().is_none() && url.port().is_none() && url.fragment().is_none_or(str::is_empty);
    let host = url.host_str()?;
    let listed = PUSH_HOSTS.contains(&host) || PUSH_DOMAINS.iter().any(|domain| host.len() > domain.len() && host.ends_with(domain));
    (plain && listed).then_some(url)
}

/// A device's subscription as kept: the push service's address, the phone's public key and its auth secret (base64url).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Subscription {
    pub endpoint: Secret,
    pub p256dh: Secret,
    pub auth: Secret,
}

/// A browser's subscription (`PushSubscription.toJSON()`: `endpoint`, `keys.p256dh`, `keys.auth`), checked field by field;
/// None unless it is one we may send to.
pub fn parse_push_subscription(raw: &Value) -> Option<Subscription> {
    let keys = raw.get("keys")?;
    // without its padding, `length` characters of the URL-safe alphabet: a point of P-256 uncompressed, a 16-byte secret
    let key = |name: &str, length: usize| {
        let key = keys.get(name)?.as_str()?.trim_end_matches('=');
        (key.len() == length && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')).then_some(key)
    };
    let url = push_endpoint(raw.get("endpoint")?.as_str()?)?;
    let (p256dh, auth) = (key("p256dh", 87)?, key("auth", 22)?);
    point(&LENIENT.decode(p256dh).ok()?)?;
    Some(Subscription { endpoint: String::from(url).into(), p256dh: p256dh.to_owned().into(), auth: auth.to_owned().into() })
}

/// These 65 bytes as a point of P-256 (uncompressed), when they are one.
fn point(bytes: &[u8]) -> Option<PublicKey> {
    (bytes.len() == 65 && bytes[0] == 4).then(|| PublicKey::from_sec1_bytes(bytes).ok()).flatten()
}

/// A subscription as devices.json keeps it, checked like a new one.
pub fn is_push_subscription(raw: &Value) -> bool {
    let browser = json!({ "endpoint": raw["endpoint"], "keys": { "p256dh": raw["p256dh"], "auth": raw["auth"] } });
    raw.as_object().is_some_and(|kept| kept.len() == 3) && parse_push_subscription(&browser).is_some_and(|parsed| raw["endpoint"].as_str() == Some(parsed.endpoint.expose()))
}

pub struct VapidKeys {
    private: SecretKey,
    /// the public key, uncompressed, in base64url: the phone's applicationServerKey
    pub public_key: String,
}

impl fmt::Debug for VapidKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VapidKeys").field("public_key", &self.public_key).finish_non_exhaustive()
    }
}

impl VapidKeys {
    fn new(private: SecretKey) -> Self {
        let public_key = b64(&uncompressed(&private.public_key()));
        Self { private, public_key }
    }
}

/// The point as browsers and RFC 8291 write it: 4, x, y.
fn uncompressed(key: &PublicKey) -> Vec<u8> {
    key.to_sec1_point(false).as_bytes().to_vec()
}

/// The keys of a JWK as the old server writes it, when its public point is the one of its private key.
fn vapid_of(jwk: &Value) -> Option<VapidKeys> {
    if jwk["kty"] != "EC" || jwk["crv"] != "P-256" {
        return None;
    }
    let part = |name: &str| LENIENT.decode(jwk[name].as_str()?).ok();
    let keys = VapidKeys::new(SecretKey::from_slice(&part("d")?).ok()?);
    let kept = [vec![4], part("x")?, part("y")?].concat();
    (b64(&kept) == keys.public_key).then_some(keys)
}

/// Random bytes of the system, for a salt and for a key.
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

fn new_key() -> SecretKey {
    loop {
        // all but one number in 2^32 is a key
        if let Ok(key) = SecretKey::from_slice(&random::<32>()) {
            return key;
        }
    }
}

/// The VAPID keys of this computer, made the first time (0600). A file that cannot be read gets new ones: the phones then
/// subscribe again.
pub fn read_or_create_vapid_keys(file: &Path) -> io::Result<VapidKeys> {
    let kept = std::fs::read(file).ok().and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
    if let Some(keys) = kept.as_ref().and_then(vapid_of) {
        return Ok(keys);
    }
    let keys = VapidKeys::new(new_key());
    let point = uncompressed(&keys.private.public_key());
    let jwk = json!({ "kty": "EC", "crv": "P-256", "x": b64(&point[1..33]), "y": b64(&point[33..]), "d": b64(&keys.private.to_bytes()) });
    write_whole(file, &format!("{jwk}\n"))?;
    Ok(keys)
}

/// The JWT a push service checks (RFC 8292): for its origin, for 12 h, signed ES256 with our private key.
pub fn vapid_jwt(keys: &VapidKeys, audience: &str, now: i64) -> String {
    let claims = json!({ "aud": audience, "exp": now.div_euclid(1000) + JWT_TTL_S, "sub": VAPID_SUBJECT });
    signed(format!("{}.{}", b64_json(&json!({ "typ": "JWT", "alg": "ES256" })), b64_json(&claims)), &keys.private)
}

fn derive<const N: usize>(secret: &[u8], salt: &[u8], info: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    Hkdf::<Sha256>::new(Some(salt), secret).expand(info, &mut out).expect("a length HKDF gives");
    out
}

/// A message encrypted for one phone (RFC 8291, aes128gcm of RFC 8188, one record): `salt` and `sender` (our key pair for
/// this message only) are drawn anew each time (`encrypt`); a test gives those of the RFC's example.
pub fn encrypt_payload(plaintext: &[u8], p256dh: &str, auth: &str, salt: &[u8; 16], sender: &SecretKey) -> Result<Vec<u8>, &'static str> {
    if plaintext.len() > MAX_PLAINTEXT {
        return Err("push message too long");
    }
    let unreadable = "a subscription that cannot be read";
    let ua_public = LENIENT.decode(p256dh).map_err(|_| unreadable)?;
    let auth = LENIENT.decode(auth).map_err(|_| unreadable)?;
    let ua_key = point(&ua_public).ok_or(unreadable)?;
    let as_public = uncompressed(&sender.public_key());
    let shared_secret = p256::ecdh::diffie_hellman(sender.to_nonzero_scalar(), ua_key.as_affine());
    let key_info = [b"WebPush: info\0".as_slice(), &ua_public, &as_public].concat();
    let ikm: [u8; 32] = derive(shared_secret.raw_secret_bytes(), &auth, &key_info);
    let cek: [u8; 16] = derive(&ikm, salt, b"Content-Encoding: aes128gcm\0");
    let nonce: [u8; 12] = derive(&ikm, salt, b"Content-Encoding: nonce\0");
    let key = LessSafeKey::new(UnboundKey::new(&AES_128_GCM, &cek).expect("a key of 16 bytes"));
    // the last (and only) record ends with its delimiter, 2
    let mut ciphertext = [plaintext, &[2]].concat();
    key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut ciphertext).map_err(|_| "cannot encrypt")?;
    let key_length = [as_public.len() as u8];
    Ok([salt.as_slice(), &RECORD_SIZE.to_be_bytes(), &key_length, &as_public, &ciphertext].concat())
}

/// `encrypt_payload` with a salt and a key pair of this message only.
pub fn encrypt(plaintext: &[u8], to: &Subscription) -> Result<Vec<u8>, &'static str> {
    encrypt_payload(plaintext, to.p256dh.expose(), to.auth.expose(), &random(), &new_key())
}

/// One POST to a push service. Its address and its headers carry what lets a message through: nothing of it is logged.
pub struct WebRequest {
    pub url: Url,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

/// What a push service answered; `body` is read for a 403 only.
pub struct WebAnswer {
    pub status: u16,
    pub body: String,
}

/// What carries a message to a push service (https.rs), behind a trait so that a test sends nothing out.
pub trait PushWire {
    /// One POST, no redirect followed. The error holds nothing of the request.
    fn post(&self, request: WebRequest) -> LocalBoxFuture<'_, Result<WebAnswer, String>>;
}

/// sent; gone: the push service no longer knows it (404, 410), or refuses it for another key than ours (403: this
/// computer made new keys), drop it; failed: anything else; refused: not an address of the allowlist, never called.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PushKind {
    Sent,
    Gone,
    Failed,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PushOutcome {
    pub kind: PushKind,
    pub status: Option<u16>,
}

/// Whether a 403 says the subscription was made for another key than ours.
fn other_key(answer: &str) -> bool {
    let said = text::slice(answer, 0, Some(2000)).to_ascii_lowercase();
    ["vapidpkhashmismatch", "do not correspond to the credentials", "public key mismatch"].iter().any(|sign| said.contains(sign))
}

/// At most 32 characters of the URL-safe alphabet: the session's id, hashed.
pub(super) fn topic_of(session_id: &str) -> String {
    text::slice(&b64(&Sha256::digest(session_id.as_bytes())), 0, Some(32))
}

/// One message to one subscription: the address checked again against the allowlist, no redirect followed, 10 s at most.
/// `urgent` asks the push service to wake the phone now (a permission, a question); its topic, a newer message of the
/// same session replaces one not yet delivered.
pub async fn send_push(subscription: &Subscription, payload: &PushPayload, keys: &VapidKeys, urgent: bool, now: i64, wire: &dyn PushWire) -> PushOutcome {
    let failed = PushOutcome { kind: PushKind::Failed, status: None };
    let Some(url) = push_endpoint(subscription.endpoint.expose()) else { return PushOutcome { kind: PushKind::Refused, status: None } };
    let message = serde_json::to_vec(payload).expect("a payload is JSON");
    let Ok(body) = encrypt(&message, subscription) else { return failed };
    let jwt = vapid_jwt(keys, &url.origin().ascii_serialization(), now);
    let headers = vec![
        ("authorization", format!("vapid t={jwt}, k={}", keys.public_key)),
        ("content-encoding", "aes128gcm".to_owned()),
        ("content-type", "application/octet-stream".to_owned()),
        ("ttl", MESSAGE_TTL_S.to_string()),
        ("urgency", if urgent { "high" } else { "normal" }.to_owned()),
        // RFC 8030 §5.4
        ("topic", topic_of(&payload.session_id)),
    ];
    let Ok(Ok(answer)) = tokio::time::timeout(SEND_TIMEOUT, wire.post(WebRequest { url, headers, body })).await else { return failed };
    let status = answer.status;
    let gone = status == 404 || status == 410 || (status == 403 && other_key(&answer.body));
    let kind = match status {
        _ if gone => PushKind::Gone,
        200..300 => PushKind::Sent,
        _ => PushKind::Failed,
    };
    PushOutcome { kind, status: Some(status) }
}

/// One page open on Snowkite: a browser of this computer (`device_id` None) or a device's; in front or not; when its user
/// last touched it (this computer's only).
#[derive(Debug, Clone, PartialEq)]
pub struct PageState {
    pub device_id: Option<String>,
    pub active: bool,
    pub input_at: i64,
}

/// The subscribed devices a notification goes to: none while a page of this computer is in front and was touched in the
/// last DESK_ACTIVE_MS (the user is there), and never a device that has Snowkite in front itself.
pub fn push_recipients(subscribed: &[String], pages: &[PageState], now: i64) -> Vec<String> {
    if pages.iter().any(|page| page.device_id.is_none() && page.active && now - page.input_at < DESK_ACTIVE_MS) {
        return Vec::new();
    }
    subscribed.iter().filter(|id| !pages.iter().any(|page| page.active && page.device_id.as_ref() == Some(id))).cloned().collect()
}

/// The prompt "Refuser" on a notification may answer: it still waits in that session, and is a yes or no (never a
/// question).
fn yes_or_no<'a>(session: Option<&'a SessionInfo>, request_id: &str) -> Option<&'a PermissionPrompt> {
    session?.permissions.iter().find(|prompt| prompt.request_id == request_id && prompt.questions.is_none())
}

/// Whether "Refuser" on a notification may answer this request.
pub fn deniable(session: Option<&SessionInfo>, request_id: &str) -> bool {
    yes_or_no(session, request_id).is_some()
}

/// Whether "Autoriser" from the native app's Live Activity may answer this request: as for "Refuser", and never one that
/// asks for keys (a phone never hands secrets over: those are answered on the computer).
pub fn allowable(session: Option<&SessionInfo>, request_id: &str) -> bool {
    yes_or_no(session, request_id).is_some_and(|prompt| prompt.secrets.as_ref().is_none_or(Vec::is_empty) && prompt.keys.is_none())
}

/// The tools whose detail is a command, a path or an address: shown in full detail; any other's input (JSON, which may
/// hold anything) is not.
const SHOWN_DETAIL: [&str; 10] = ["Bash", "Read", "Write", "Edit", "MultiEdit", "NotebookEdit", "WebFetch", "WebSearch", "Glob", "Grep"];

/// A tool call's detail when it may be shown on a phone, else nothing (SHOWN_DETAIL).
pub fn shown_detail(prompt: &PermissionPrompt) -> &str {
    if SHOWN_DETAIL.contains(&prompt.tool.as_str()) { &prompt.detail } else { "" }
}

/// The words of a notification's buttons.
pub(super) fn labels() -> PushLabels {
    let words = &st().push;
    PushLabels { allow: words.allow.to_owned(), deny: words.deny.to_owned(), denied: words.denied.to_owned() }
}

/// What the notification says, at the detail level of the settings: discreet, nothing of the session; name, which one and
/// what it waits for; full, also the tool and a short line (the command or the path, the question, the end of its last
/// message, the error), never a file's content. A permission of this computer carries its request, which "Refuser"
/// answers.
pub fn push_payload(session: &SessionInfo, kind: &AttentionKind, detail: &PushDetail) -> PushPayload {
    let words = &st().push;
    let asked = matches!(kind, AttentionKind::Permission | AttentionKind::Question).then(|| session.permissions.last()).flatten();
    // the buttons of a notification answer this computer's sessions only, never a machine's
    let answerable = asked.filter(|prompt| *kind == AttentionKind::Permission && prompt.questions.is_none() && session.machine.is_none());
    let name = display_name(&session.name, session.title.as_deref());
    let (title, body) = match detail {
        PushDetail::Discreet => ("Snowkite".to_owned(), words.discreet.to_owned()),
        PushDetail::Name => {
            let waiting = match kind {
                AttentionKind::Permission => words.waiting.permission,
                AttentionKind::Question => words.waiting.question,
                AttentionKind::Error => words.waiting.error,
                _ => words.waiting.finished,
            };
            ("Snowkite".to_owned(), waiting(&cut(name, 60)))
        }
        _ => {
            let summary = match kind {
                AttentionKind::Error => session.error.clone().unwrap_or_default(),
                AttentionKind::Finished => without_formats(&session.last_message),
                _ => match asked {
                    Some(prompt) => match prompt.questions.as_ref().and_then(|questions| questions.first()) {
                        Some(question) => question.question.clone(),
                        None if SHOWN_DETAIL.contains(&prompt.tool.as_str()) => (words.tool)(&prompt.tool, &prompt.detail),
                        None => prompt.tool.clone(),
                    },
                    None => String::new(),
                },
            };
            let notifier = &st().notifier;
            let waits = match kind {
                AttentionKind::Permission => notifier.permission,
                AttentionKind::Question => notifier.question,
                AttentionKind::Error => notifier.error,
                _ => notifier.finished,
            };
            (cut(&format!("{name} {waits}"), 100), cut(&summary, SUMMARY))
        }
    };
    PushPayload { title, body, session_id: session.id.clone(), kind: kind.clone(), request_id: answerable.map(|prompt| prompt.request_id.clone()), labels: labels() }
}
