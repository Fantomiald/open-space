//! server/apns.ts without the connection (http2.rs): notifications to the native Atrium app (iOS) through Apple's push
//! service, for a phone that runs the app instead of the page. It sends only once the user gave this computer an APNs key
//! (OFFICE_DIR/apns.json, 0600: the key id, the team id, the app's bundle id and the .p8 key) and a device registered its
//! token, and only to Apple's two hosts. The token belongs to a device (kept with it, so unlinking drops it). Nothing
//! here logs a token or a key.

use std::{cell::RefCell, fmt, path::Path};

use futures_util::future::LocalBoxFuture;
use p256::SecretKey;
use serde::Serialize;
use serde_json::json;
use shared::types::{AttentionKind, Glance, PushPayload, Secret};

use super::web::{b64_json, signed, topic_of};
use crate::base::json::{self, Value};

pub const APNS_PRODUCTION: &str = "api.push.apple.com";
pub const APNS_SANDBOX: &str = "api.sandbox.push.apple.com";

/// Apple refuses a token older than an hour and asks not to make one more often than every 20 minutes.
const JWT_REUSE_S: i64 = 40 * 60;
const MESSAGE_TTL_S: i64 = 24 * 3600;
/// What a Live Activity or a widget shows is worth nothing later: the next change says more.
const GLANCE_TTL_S: i64 = 3600;

/// A device's registration: its APNs token (hex), and whether the app was built for Apple's sandbox (a development build).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApnsRegistration {
    pub token: Secret,
    pub sandbox: bool,
}

/// What this computer signs with: the key Apple gave the user, its id, their team, and the app it speaks for (the topic).
pub struct ApnsConfig {
    pub key_id: String,
    pub team_id: String,
    pub topic: String,
    key: SecretKey,
}

impl fmt::Debug for ApnsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApnsConfig").field("key_id", &self.key_id).field("team_id", &self.team_id).field("topic", &self.topic).finish_non_exhaustive()
    }
}

/// A token in hex of a plausible length, lower case.
fn hex_token(raw: &Value) -> Option<Secret> {
    let token = raw.as_str()?.to_ascii_lowercase();
    ((64..=200).contains(&token.len()) && token.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then(|| token.into())
}

/// A registration as a device sends it: a hex token of a plausible length, and the sandbox flag.
pub fn parse_apns_registration(raw: &Value) -> Option<ApnsRegistration> {
    Some(ApnsRegistration { sandbox: raw.get("sandbox")?.as_bool()?, token: hex_token(raw.get("token")?)? })
}

/// The token of a Live Activity as a device sends it, None for anything else.
pub fn parse_activity_token(raw: &Value) -> Option<Secret> {
    hex_token(raw)
}

/// A registration as devices.json keeps it, checked like a new one.
pub fn is_apns_registration(raw: &Value) -> bool {
    parse_apns_registration(raw).is_some() && raw.as_object().is_some_and(|kept| kept.len() == 2)
}

/// An id of Apple's: ten capital letters or digits.
fn apple_id(id: &str) -> bool {
    id.len() == 10 && id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// Two or more names of letters, digits and dashes, a dot between.
fn bundle_id(id: &str) -> bool {
    id.contains('.') && id.split('.').all(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
}

/// The key of a PEM text, read as Node reads it: what stands before its BEGIN line or after its END line changes
/// nothing, nor do blanks at the end of a line.
fn private_key(pem: &str) -> Option<SecretKey> {
    let begins = |line: &&str| !(line.starts_with("-----BEGIN ") && line.ends_with("PRIVATE KEY-----"));
    let mut block = String::new();
    for line in pem.lines().map(str::trim_end).skip_while(begins) {
        block.push_str(line);
        block.push('\n');
        if line.starts_with("-----END ") {
            break;
        }
    }
    SecretKey::from_pem(&block).ok()
}

/// The APNs settings of OFFICE_DIR/apns.json, None when there are none (no file, or not usable): then nothing is sent.
pub fn read_apns_config(file: &Path) -> Option<ApnsConfig> {
    let raw = json::parse(&std::fs::read_to_string(file).ok()?)?;
    let text = |name: &str| raw.get(name)?.as_str().map(str::to_owned);
    let (key_id, team_id, topic) = (text("keyId")?, text("teamId")?, text("topic")?);
    if !apple_id(&key_id) || !apple_id(&team_id) || !bundle_id(&topic) {
        return None;
    }
    let key = private_key(&text("key")?)?;
    Some(ApnsConfig { key_id, team_id, topic, key })
}

/// The provider token Apple asks for (ES256), made at `issued_at` (seconds).
pub fn apns_jwt(config: &ApnsConfig, issued_at: i64) -> String {
    let header = b64_json(&json!({ "alg": "ES256", "kid": config.key_id }));
    signed(format!("{header}.{}", b64_json(&json!({ "iss": config.team_id, "iat": issued_at }))), &config.key)
}

/// The notification's category the app registers, whose action "Refuser" denies a permission (never allows it).
pub const PERMISSION_CATEGORY: &str = "permission";

fn urgent(kind: &AttentionKind) -> bool {
    matches!(kind, AttentionKind::Permission | AttentionKind::Question)
}

/// What Apple delivers to the phone: the alert of the payload (push_payload, at the detail level of the settings), grouped
/// by session, time-sensitive when a session waits for a yes or an answer; the session and the request ride along for the
/// app (opening the thread, the "Refuser" action), under `body`, where expo-notifications reads a remote notification's
/// data. With `glance`, it also wakes the app a moment, to draw its widget.
pub fn apns_body(payload: &PushPayload, glance: Option<&Glance>) -> Value {
    let mut aps = json!({
        "alert": { "title": payload.title, "body": payload.body },
        "sound": "default",
        "thread-id": payload.session_id,
        "interruption-level": if urgent(&payload.kind) { "time-sensitive" } else { "active" },
    });
    let mut data = json!({ "sessionId": payload.session_id, "kind": payload.kind });
    if let Some(request_id) = &payload.request_id {
        aps["category"] = json!(PERMISSION_CATEGORY);
        data["requestId"] = json!(request_id);
    }
    if let Some(glance) = glance {
        aps["content-available"] = json!(1);
        data["glance"] = json!(glance);
    }
    json!({ "aps": aps, "body": data })
}

/// sent; gone: Apple no longer knows the token (410, or a bad token), drop it; failed: anything else, a token for another
/// app (DeviceTokenNotForTopic: the bundle id of apns.json is wrong, every token would say so) included.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ApnsKind {
    Sent,
    Gone,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApnsOutcome {
    pub kind: ApnsKind,
    pub status: Option<u16>,
    pub reason: Option<String>,
}

impl ApnsOutcome {
    /// " (410 Unregistered)", for the log; nothing when Apple gave no answer.
    pub(super) fn said(&self) -> String {
        let reason = self.reason.as_ref().map(|reason| format!(" {reason}")).unwrap_or_default();
        self.status.map(|status| format!(" ({status}{reason})")).unwrap_or_default()
    }
}

/// One request to Apple. Its path holds the device's token and its headers the provider token: nothing of it is logged.
pub struct ApnsRequest {
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

/// Apple's status, and its reason for a refusal.
#[derive(Debug, Clone, PartialEq)]
pub struct ApnsAnswer {
    pub status: u16,
    pub reason: Option<String>,
}

/// What carries a request to Apple (http2.rs), behind a trait so that a test sends nothing out.
pub trait ApnsWire {
    /// The error holds nothing of the request.
    fn send(&self, host: &'static str, request: ApnsRequest) -> LocalBoxFuture<'_, Result<ApnsAnswer, String>>;
}

/// One notification to one device, to the host its build speaks to; 10 s at most.
pub async fn send_apns(
    registration: &ApnsRegistration,
    payload: &PushPayload,
    config: &ApnsConfig,
    jwt: &str,
    now: i64,
    wire: &dyn ApnsWire,
    glance: Option<&Glance>,
) -> ApnsOutcome {
    let headers = vec![
        ("apns-topic", config.topic.clone()),
        ("apns-push-type", "alert".to_owned()),
        ("apns-priority", if urgent(&payload.kind) { "10" } else { "5" }.to_owned()),
        ("apns-expiration", (now.div_euclid(1000) + MESSAGE_TTL_S).to_string()),
        // at most 64 bytes: the session's id, hashed, so a newer notification of the same session replaces the one shown
        ("apns-collapse-id", topic_of(&payload.session_id)),
    ];
    deliver(registration, headers, &apns_body(payload, glance), jwt, wire).await
}

/// The Live Activity's name in the app (expo-widgets' createLiveActivity), which picks its layout.
const ACTIVITY: &str = "SessionsActivity";

/// The Live Activity's new content, in the shape expo-widgets reads: its name, and its props as JSON text. `ends`: its
/// last, gone at once.
pub fn activity_body(glance: &Glance, ends: bool, now: i64) -> Value {
    let timestamp = now.div_euclid(1000);
    let mut props = json!(glance);
    props["lines"] = json!([]);
    let mut aps = json!({ "timestamp": timestamp, "event": if ends { "end" } else { "update" }, "content-state": { "name": ACTIVITY, "props": props.to_string() } });
    if ends {
        aps["dismissal-date"] = json!(timestamp);
    }
    json!({ "aps": aps })
}

/// An update of a running Live Activity (`activity`: its own token), at once when `urgent`, else when iOS sees fit.
#[expect(clippy::too_many_arguments, reason = "what a request to Apple is made of")]
pub async fn send_apns_activity(
    activity: &ApnsRegistration,
    glance: &Glance,
    ends: bool,
    urgent: bool,
    config: &ApnsConfig,
    jwt: &str,
    now: i64,
    wire: &dyn ApnsWire,
) -> ApnsOutcome {
    let headers = vec![
        ("apns-topic", format!("{}.push-type.liveactivity", config.topic)),
        ("apns-push-type", "liveactivity".to_owned()),
        ("apns-priority", if urgent { "10" } else { "5" }.to_owned()),
        ("apns-expiration", (now.div_euclid(1000) + GLANCE_TTL_S).to_string()),
    ];
    deliver(activity, headers, &activity_body(glance, ends, now), jwt, wire).await
}

/// A silent push that wakes the app to draw its widget: iOS delivers it when it sees fit, and only the latest one.
pub async fn send_apns_glance(registration: &ApnsRegistration, glance: &Glance, config: &ApnsConfig, jwt: &str, now: i64, wire: &dyn ApnsWire) -> ApnsOutcome {
    let headers = vec![
        ("apns-topic", config.topic.clone()),
        ("apns-push-type", "background".to_owned()),
        ("apns-priority", "5".to_owned()),
        ("apns-expiration", (now.div_euclid(1000) + GLANCE_TTL_S).to_string()),
        ("apns-collapse-id", "glance".to_owned()),
    ];
    deliver(registration, headers, &json!({ "aps": { "content-available": 1 }, "body": { "glance": glance } }), jwt, wire).await
}

async fn deliver(to: &ApnsRegistration, mut headers: Vec<(&'static str, String)>, body: &Value, jwt: &str, wire: &dyn ApnsWire) -> ApnsOutcome {
    headers.insert(0, ("authorization", format!("bearer {jwt}")));
    let host = if to.sandbox { APNS_SANDBOX } else { APNS_PRODUCTION };
    let request = ApnsRequest { path: format!("/3/device/{}", to.token.expose()), headers, body: body.to_string() };
    let Ok(ApnsAnswer { status, reason }) = wire.send(host, request).await else { return ApnsOutcome { kind: ApnsKind::Failed, status: None, reason: None } };
    let bad_token = status == 400 && reason.as_deref().is_some_and(|reason| reason == "BadDeviceToken" || reason == "Unregistered");
    let kind = match status {
        _ if status == 410 || bad_token => ApnsKind::Gone,
        200 => ApnsKind::Sent,
        _ => ApnsKind::Failed,
    };
    ApnsOutcome { kind, status: Some(status), reason }
}

/// The provider token last made: itself, when, and for which key.
struct Made {
    jwt: String,
    at: i64,
    signer: String,
}

/// The provider token, made again once it is JWT_REUSE_S old, or at once for another key or team (apns.json changed).
/// One for the server: Apple refuses a computer that makes too many.
#[derive(Default)]
pub struct ApnsTokens {
    made: RefCell<Option<Made>>,
}

impl ApnsTokens {
    pub fn token(&self, config: &ApnsConfig, now_ms: i64) -> String {
        let now = now_ms.div_euclid(1000);
        let signer = format!("{}|{}", config.key_id, config.team_id);
        let mut made = self.made.borrow_mut();
        match &*made {
            Some(kept) if kept.signer == signer && now - kept.at < JWT_REUSE_S => kept.jwt.clone(),
            _ => made.insert(Made { jwt: apns_jwt(config, now), at: now, signer }).jwt.clone(),
        }
    }
}
