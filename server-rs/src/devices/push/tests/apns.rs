use std::cell::RefCell;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{AttentionKind, PushLabels, PushPayload, Secret};

use super::node;
use crate::devices::push::apns::*;

pub fn token() -> String {
    "a".repeat(64)
}

pub fn registration(sandbox: bool) -> ApnsRegistration {
    ApnsRegistration { token: token().into(), sandbox }
}

/// A key as Apple gives it (.p8, PKCS#8 PEM), its public point beside it.
fn pem(kind: &str) -> (String, Vec<u8>) {
    let script = "
        const { generateKeyPairSync } = await import('node:crypto');
        const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
        const { x, y } = publicKey.export({ format: 'jwk' });
        const point = Buffer.concat([Buffer.from([4]), Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')]);
        console.log(JSON.stringify([privateKey.export({ type: process.argv[1], format: 'pem' }), point.toString('base64url')]));
    ";
    let (pem, point): (String, String) = serde_json::from_slice(&node(script, &[kind])).unwrap();
    (pem, URL_SAFE_NO_PAD.decode(point).unwrap())
}

fn settings(key_id: &str, key: &str) -> Value {
    json!({ "keyId": key_id, "teamId": "TEAM123456", "topic": "app.openspace.mobile", "key": key })
}

fn read(settings: &Value) -> Option<ApnsConfig> {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("apns.json");
    std::fs::write(&file, settings.to_string()).unwrap();
    read_apns_config(&file)
}

pub fn config() -> ApnsConfig {
    config_of("ABC123DEFG")
}

fn config_of(key_id: &str) -> ApnsConfig {
    read(&settings(key_id, &pem("pkcs8").0)).unwrap()
}

pub fn payload(kind: AttentionKind, request_id: Option<&str>) -> PushPayload {
    PushPayload {
        session_id: "s1".to_owned(),
        kind,
        request_id: request_id.map(str::to_owned),
        title: "api-refactor attend".to_owned(),
        body: "Bash : npm test".to_owned(),
        labels: PushLabels { allow: "Autoriser".to_owned(), deny: "Refuser".to_owned(), denied: "Refusé".to_owned() },
    }
}

fn permission() -> PushPayload {
    payload(AttentionKind::Permission, Some("r1"))
}

/// Apple, answering `status` and keeping what it was sent.
#[derive(Default)]
pub struct Apple {
    pub status: u16,
    pub reason: Option<String>,
    pub sent: RefCell<Vec<(&'static str, ApnsRequest)>>,
}

impl Apple {
    pub fn answering(status: u16, reason: Option<&str>) -> Self {
        Self { status, reason: reason.map(str::to_owned), ..Self::default() }
    }

    pub fn header(&self, call: usize, name: &str) -> String {
        self.sent.borrow()[call].1.headers.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone()).unwrap_or_default()
    }

    pub fn body(&self, call: usize) -> Value {
        serde_json::from_str(&self.sent.borrow()[call].1.body).unwrap()
    }
}

impl ApnsWire for Apple {
    fn send(&self, host: &'static str, request: ApnsRequest) -> LocalBoxFuture<'_, Result<ApnsAnswer, String>> {
        self.sent.borrow_mut().push((host, request));
        let answer = ApnsAnswer { status: self.status, reason: self.reason.clone() };
        Box::pin(async move { if answer.status == 0 { Err("offline".to_owned()) } else { Ok(answer) } })
    }
}

/// takes a hex token of a plausible length and the sandbox flag, nothing else
#[test]
fn takes_a_hex_token_and_the_sandbox_flag() {
    let parsed = parse_apns_registration(&json!({ "token": token().to_uppercase(), "sandbox": false, "extra": 1 }));
    assert_eq!(parsed, Some(registration(false)));
    for bad in [
        json!({ "token": "zz".repeat(32), "sandbox": false }),
        json!({ "token": "ab", "sandbox": false }),
        json!({ "token": "a".repeat(201), "sandbox": false }),
        json!({ "token": token() }),
        json!("x"),
    ] {
        assert_eq!(parse_apns_registration(&bad), None, "{bad}");
    }
    assert!(is_apns_registration(&json!({ "token": token(), "sandbox": true })));
    assert!(!is_apns_registration(&json!({ "token": token(), "sandbox": true, "extra": 1 })));
    assert_eq!(serde_json::to_value(registration(true)).unwrap(), json!({ "token": token(), "sandbox": true }));
    assert!(!format!("{:?}", registration(true)).contains(&token()));
}

// not carried: is kept with the device, dropped when Apple no longer knows it, unless it changed meanwhile
// because: it tests server/devices.ts, which the linked devices (devices::linked) carry over, not this folder

/// are read from the file, and none when it is missing or wrong
#[test]
fn are_read_from_the_file() {
    assert!(read_apns_config(std::path::Path::new("/nowhere/apns.json")).is_none());
    let (key, _) = pem("pkcs8");
    assert_eq!(read(&settings("ABC123DEFG", &key)).unwrap().topic, "app.openspace.mobile");
    assert!(read(&settings("ABC123DEFG", &pem("sec1").0)).is_some());
    assert!(read(&settings("abc", &key)).is_none());
    assert!(read(&settings("ABC123DEFG", "not a key")).is_none());
    for (name, value) in [("teamId", "TEAM"), ("topic", "noDot"), ("topic", "a b.c")] {
        let mut wrong = settings("ABC123DEFG", &key);
        wrong[name] = json!(value);
        assert!(read(&wrong).is_none(), "{name} {value}");
    }
    let shown = format!("{:?}", read(&settings("ABC123DEFG", &key)).unwrap());
    assert!(!shown.contains("PRIVATE") && shown.contains("ABC123DEFG"), "{shown}");
}

#[test]
fn reads_a_key_file_as_node_does() {
    let script = r"
        const { generateKeyPairSync, createPrivateKey } = await import('node:crypto');
        const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
        const k = privateKey.export({ type: 'pkcs8', format: 'pem' }), sec1 = privateKey.export({ type: 'sec1', format: 'pem' });
        const variants = {
          'a blank line after': k + '\n', 'two blank lines after': k + '\n\n', 'a space after': k + ' ', 'a space after the END line': k.trimEnd() + ' \n',
          'CRLF and a blank line': k.replace(/\n/g, '\r\n') + '\r\n', 'blank lines before': '\n\n' + k, 'words before and after': 'Key of acme\n' + k + 'kept safe\n',
          'spaces at the end of each line': k.replace(/\n/g, '  \n'), 'no newline at the end': k.trimEnd(), 'indented': k.replace(/^/gm, '  '),
          'the curve before the key, as openssl writes it': '-----BEGIN EC PARAMETERS-----\nBggqhkjOPQMBBw==\n-----END EC PARAMETERS-----\n' + sec1,
          'cut short': k.slice(0, 80), 'empty': '',
        };
        const reads = (key) => { try { return createPrivateKey(key).asymmetricKeyType === 'ec'; } catch { return false; } };
        console.log(JSON.stringify(Object.entries(variants).map(([name, key]) => [name, key, reads(key)])));
    ";
    let cases: Vec<(String, String, bool)> = serde_json::from_slice(&node(script, &[])).unwrap();
    let wrong: Vec<&str> = cases.iter().filter(|(_, key, reads)| self::read(&settings("ABC123DEFG", key)).is_some() != *reads).map(|(name, ..)| name.as_str()).collect();
    assert_eq!(wrong, Vec::<&str>::new(), "read otherwise than by node");
}

/// sign the provider token Apple checks (ES256, the key id, the team)
#[test]
fn sign_the_provider_token_apple_checks() {
    use p256::ecdsa::signature::Verifier;
    let (key, point) = pem("pkcs8");
    let jwt = apns_jwt(&read(&settings("ABC123DEFG", &key)).unwrap(), 1_700_000_000);
    let parts: Vec<&str> = jwt.split('.').collect();
    let decode = |text: &str| URL_SAFE_NO_PAD.decode(text).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&decode(parts[0])).unwrap(), json!({ "alg": "ES256", "kid": "ABC123DEFG" }));
    assert_eq!(serde_json::from_slice::<Value>(&decode(parts[1])).unwrap(), json!({ "iss": "TEAM123456", "iat": 1_700_000_000 }));
    let public = p256::ecdsa::VerifyingKey::from_sec1_bytes(&point).unwrap();
    public.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &p256::ecdsa::Signature::from_slice(&decode(parts[2])).unwrap()).unwrap();
}

/// make the provider token again only once it is 40 minutes old
#[test]
fn make_the_provider_token_again_only_once_old() {
    let (tokens, config) = (ApnsTokens::default(), config());
    let first = tokens.token(&config, 0);
    assert_eq!(tokens.token(&config, 39 * 60_000), first);
    assert_ne!(tokens.token(&config, 40 * 60_000), first);
}

/// makes the provider token again at once for another key
#[test]
fn makes_the_provider_token_again_at_once_for_another_key() {
    let tokens = ApnsTokens::default();
    let first = tokens.token(&config(), 1_800_000_000_000);
    let second = tokens.token(&config_of("ZYX987WVUT"), 1_800_000_060_000);
    assert_ne!(second, first);
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(second.split('.').next().unwrap()).unwrap()).unwrap();
    assert_eq!(header["kid"], "ZYX987WVUT");
}

/// goes to the host of the build, time-sensitive with the "Refuser" category for a permission
#[tokio::test]
async fn goes_to_the_host_of_the_build() {
    let (apple, config) = (Apple::answering(200, None), config());
    let sent = send_apns(&registration(false), &permission(), &config, "jwt", 1_000, &apple, None).await;
    assert_eq!(sent, ApnsOutcome { kind: ApnsKind::Sent, status: Some(200), reason: None });
    send_apns(&registration(true), &payload(AttentionKind::Finished, None), &config, "jwt", 1_000, &apple, None).await;
    let hosts: Vec<&str> = apple.sent.borrow().iter().map(|(host, _)| *host).collect();
    assert_eq!(hosts, [APNS_PRODUCTION, APNS_SANDBOX]);
    assert_eq!((APNS_PRODUCTION, APNS_SANDBOX), ("api.push.apple.com", "api.sandbox.push.apple.com"));
    assert_eq!(apple.sent.borrow()[0].1.path, format!("/3/device/{}", token()));
    assert_eq!(apple.header(0, "authorization"), "bearer jwt");
    assert_eq!(apple.header(0, "apns-topic"), "app.openspace.mobile");
    assert_eq!(apple.header(0, "apns-push-type"), "alert");
    assert_eq!(apple.header(0, "apns-expiration"), "86401");
    assert_eq!(apple.header(0, "apns-priority"), "10");
    assert_eq!(apple.header(1, "apns-priority"), "5");
    assert_eq!(apple.header(0, "apns-collapse-id"), "6LwWPILu4YczKIx9SsY22zpt6wE-8tN7");
    assert_eq!(apple.body(0), apns_body(&permission(), None));
    let expected = json!({ "alert": { "title": "api-refactor attend", "body": "Bash : npm test" }, "sound": "default", "thread-id": "s1", "category": "permission", "interruption-level": "time-sensitive" });
    assert_eq!(apns_body(&permission(), None)["aps"], expected);
    assert_eq!(apns_body(&permission(), None)["body"], json!({ "sessionId": "s1", "kind": "permission", "requestId": "r1" }));
    assert_eq!(apple.body(1)["aps"].get("category"), None);
    assert_eq!(apple.body(1)["aps"]["interruption-level"], "active");
}

/// tells a token Apple no longer knows from any other failure
#[tokio::test]
async fn tells_a_token_apple_no_longer_knows_from_any_other_failure() {
    let config = config();
    let outcome = async |status, reason| send_apns(&registration(false), &permission(), &config, "jwt", 0, &Apple::answering(status, reason), None).await.kind;
    assert_eq!(outcome(410, None).await, ApnsKind::Gone);
    assert_eq!(outcome(400, Some("BadDeviceToken")).await, ApnsKind::Gone);
    assert_eq!(outcome(400, Some("Unregistered")).await, ApnsKind::Gone);
    assert_eq!(outcome(403, Some("ExpiredProviderToken")).await, ApnsKind::Failed);
    // offline
    assert_eq!(outcome(0, None).await, ApnsKind::Failed);
}

/// keeps every token when Apple says they are for another app: the bundle id is wrong, not the phones
#[tokio::test]
async fn keeps_every_token_when_they_are_for_another_app() {
    let apple = Apple::answering(400, Some("DeviceTokenNotForTopic"));
    let outcome = send_apns(&registration(false), &permission(), &config(), "jwt", 0, &apple, None).await;
    assert_eq!(outcome, ApnsOutcome { kind: ApnsKind::Failed, status: Some(400), reason: Some("DeviceTokenNotForTopic".to_owned()) });
}

/// is hex and nothing else, null once there is none
#[test]
fn takes_the_token_of_a_live_activity_as_hex_only() {
    assert_eq!(parse_activity_token(&json!("AB".repeat(40))), Some(Secret::from("ab".repeat(40))));
    for bad in [json!("../x"), json!(12), Value::Null, json!("ab".repeat(200)), json!("zz".repeat(40))] {
        assert_eq!(parse_activity_token(&bad), None, "{bad}");
    }
}
