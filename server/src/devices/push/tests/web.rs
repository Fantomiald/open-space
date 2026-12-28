use std::cell::RefCell;

use base64::Engine;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{AttentionKind, PushDetail, PushPayload, Secret};

use super::{PERMISSION, node, permission, question, session};
use crate::devices::push::web::*;

/// RFC 8291 §5 and Appendix A: the receiver's keys, the sender's private key, the salt, and the message they make.
pub const PLAINTEXT: &str = "When I grow up, I want to be a watermelon";
pub const UA_PUBLIC: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
pub const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
pub const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
const AS_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
const BODY: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";
const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/abc";

fn decode(text: &str) -> Vec<u8> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text).unwrap()
}

pub fn subscription() -> Subscription {
    Subscription { endpoint: ENDPOINT.to_owned().into(), p256dh: UA_PUBLIC.to_owned().into(), auth: AUTH.to_owned().into() }
}

fn keys_in(folder: &tempfile::TempDir) -> VapidKeys {
    read_or_create_vapid_keys(&folder.path().join("push-vapid.json")).unwrap()
}

/// A push service that answers `status` and keeps what it was sent.
#[derive(Default)]
pub struct Service {
    pub statuses: RefCell<Vec<u16>>,
    pub answer: RefCell<String>,
    pub sent: RefCell<Vec<WebRequest>>,
}

impl Service {
    pub fn answering(status: u16) -> Self {
        Self { statuses: RefCell::new(vec![status]), ..Self::default() }
    }

    pub fn header(&self, call: usize, name: &str) -> String {
        self.sent.borrow()[call].headers.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone()).unwrap_or_default()
    }
}

impl PushWire for Service {
    fn post(&self, request: WebRequest) -> LocalBoxFuture<'_, Result<WebAnswer, String>> {
        self.sent.borrow_mut().push(request);
        let statuses = self.statuses.borrow();
        let status = *statuses.get(self.sent.borrow().len() - 1).or_else(|| statuses.last()).unwrap_or(&201);
        let body = self.answer.borrow().clone();
        Box::pin(async move { Ok(WebAnswer { status, body }) })
    }
}

/// gives the RFC 8291 example byte for byte
#[test]
fn gives_the_rfc_8291_example_byte_for_byte() {
    let sender = p256::SecretKey::from_slice(&decode(AS_PRIVATE)).unwrap();
    let salt: [u8; 16] = decode(SALT).try_into().unwrap();
    let body = encrypt_payload(PLAINTEXT.as_bytes(), UA_PUBLIC, AUTH, &salt, &sender).unwrap();
    assert_eq!(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body), BODY);
}

#[test]
fn draws_a_salt_and_a_key_of_its_own_for_each_message() {
    let first = encrypt(PLAINTEXT.as_bytes(), &subscription()).unwrap();
    let second = encrypt(PLAINTEXT.as_bytes(), &subscription()).unwrap();
    assert_ne!(first[..16], second[..16]);
    assert_ne!(first[21..86], second[21..86]);
    assert_eq!(first.len(), BODY.len() * 3 / 4);
}

#[test]
fn refuses_what_does_not_fit_one_record() {
    assert!(encrypt(&[b'a'; 4079], &subscription()).is_ok());
    assert!(encrypt(&[b'a'; 4080], &subscription()).is_err());
}

/// sign a JWT for the push service’s origin, under 24 h, that their public key verifies
#[test]
fn signs_a_jwt_for_the_push_services_origin() {
    use p256::ecdsa::signature::Verifier;
    let folder = tempfile::tempdir().unwrap();
    let keys = keys_in(&folder);
    let now = 1_800_000_000_000;
    let jwt = vapid_jwt(&keys, "https://fcm.googleapis.com", now);
    let parts: Vec<&str> = jwt.split('.').collect();
    let key = p256::ecdsa::VerifyingKey::from_sec1_bytes(&decode(&keys.public_key)).unwrap();
    let signature = p256::ecdsa::Signature::from_slice(&decode(parts[2])).unwrap();
    key.verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&decode(parts[0])).unwrap(), json!({ "typ": "JWT", "alg": "ES256" }));
    let claims: Value = serde_json::from_slice(&decode(parts[1])).unwrap();
    assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    let expires = claims["exp"].as_i64().unwrap();
    assert!(expires > now / 1000 && expires <= now / 1000 + 24 * 3600);
    assert!(claims["sub"].as_str().unwrap().starts_with("mailto:"));
}

/// are made once: the next start reads the same, so the phones’ subscriptions stay good
#[test]
fn are_made_once() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("made/push-vapid.json");
    let first = read_or_create_vapid_keys(&file).unwrap();
    assert_eq!(read_or_create_vapid_keys(&file).unwrap().public_key, first.public_key);
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept.as_object().unwrap().keys().collect::<Vec<_>>(), ["kty", "crv", "x", "y", "d"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(!format!("{first:?}").contains(kept["d"].as_str().unwrap()));
}

#[test]
fn reads_the_keys_the_old_server_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("push-vapid.json");
    // the file the old server made, in its own words: Node draws the key and says the public half a page subscribes with
    let script = "import { generateKeyPairSync } from 'node:crypto';
        import { writeFileSync } from 'node:fs';
        const { kty, crv, x, y, d } = generateKeyPairSync('ec', { namedCurve: 'P-256' }).privateKey.export({ format: 'jwk' });
        writeFileSync(process.argv[1], `${JSON.stringify({ kty, crv, x, y, d })}\\n`);
        console.log(Buffer.concat([Buffer.from([4]), Buffer.from(x, 'base64url'), Buffer.from(y, 'base64url')]).toString('base64url'))";
    let printed = node(script, &[file.to_str().unwrap()]);
    let written = std::fs::read_to_string(&file).unwrap();
    assert_eq!(read_or_create_vapid_keys(&file).unwrap().public_key, String::from_utf8(printed).unwrap().trim());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written, "read, not replaced");
}

#[test]
fn makes_new_keys_over_a_file_that_is_not_a_key() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("push-vapid.json");
    let good = read_or_create_vapid_keys(&file).unwrap().public_key;
    let other = read_or_create_vapid_keys(&folder.path().join("other.json")).unwrap();
    let mut mixed: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let foreign: Value = serde_json::from_str(&std::fs::read_to_string(folder.path().join("other.json")).unwrap()).unwrap();
    mixed["d"] = foreign["d"].clone();
    for text in ["not json", "{}", &mixed.to_string()] {
        std::fs::write(&file, text).unwrap();
        let made = read_or_create_vapid_keys(&file).unwrap().public_key;
        assert!(made != good && made != other.public_key, "{text}");
    }
}

/// are the allowlist’s, over https on their own port, and nothing that looks like them
#[test]
fn are_the_allowlists_and_nothing_that_looks_like_them() {
    for address in [
        "https://fcm.googleapis.com/fcm/send/x",
        "https://updates.push.services.mozilla.com/wpush/v2/x",
        "https://web.push.apple.com/QH",
        "https://wns2-par02p.notify.windows.com/w/?token=x",
        "https://fcm.googleapis.com:443/x",
    ] {
        assert!(push_endpoint(address).is_some(), "{address}");
    }
    let long = format!("https://fcm.googleapis.com/{}", "x".repeat(2100));
    for address in [
        "http://fcm.googleapis.com/x",
        "https://fcm.googleapis.com:8443/x",
        "https://user:pass@fcm.googleapis.com/x",
        "https://:pass@fcm.googleapis.com/x",
        "https://fcm.googleapis.com.evil.example/x",
        "https://evil.fcm.googleapis.com/x",
        "https://push.apple.com/x",
        "https://.push.apple.com/x",
        "https://notpush.apple.com/x",
        "https://web.push.apple.com.evil.example/x",
        "https://fcm.googleapis.com./x",
        "https://127.0.0.1/x",
        "https://localhost/x",
        "https://fcm.googleapis.com/x#y",
        &long,
        "fcm.googleapis.com/x",
    ] {
        assert!(push_endpoint(address).is_none(), "{address}");
    }
}

/// take a subscription only with a key on the curve and a 16-byte secret
#[test]
fn takes_a_subscription_only_with_a_key_on_the_curve() {
    let keys = json!({ "p256dh": UA_PUBLIC, "auth": AUTH });
    assert_eq!(parse_push_subscription(&json!({ "endpoint": ENDPOINT, "keys": keys })), Some(subscription()));
    assert_eq!(parse_push_subscription(&json!({ "endpoint": ENDPOINT, "keys": { "p256dh": format!("{UA_PUBLIC}="), "auth": format!("{AUTH}==") } })), Some(subscription()));
    let off = format!("BA{}", &UA_PUBLIC[2..]);
    assert_eq!(parse_push_subscription(&json!({ "endpoint": ENDPOINT, "keys": { "p256dh": off, "auth": AUTH } })), None, "not a point of P-256");
    assert_eq!(parse_push_subscription(&json!({ "endpoint": ENDPOINT, "keys": { "p256dh": UA_PUBLIC, "auth": "AAAA" } })), None);
    assert_eq!(parse_push_subscription(&json!({ "endpoint": "https://example.com/push", "keys": keys })), None);
    assert_eq!(parse_push_subscription(&json!([ENDPOINT])), None);
}

#[test]
fn checks_a_stored_subscription_like_a_new_one() {
    let kept = serde_json::to_value(subscription()).unwrap();
    assert_eq!(kept, json!({ "endpoint": ENDPOINT, "p256dh": UA_PUBLIC, "auth": AUTH }));
    assert!(is_push_subscription(&kept));
    for bad in [
        json!({ "endpoint": ENDPOINT, "p256dh": UA_PUBLIC }),
        json!({ "endpoint": ENDPOINT, "p256dh": UA_PUBLIC, "auth": AUTH, "more": 1 }),
        json!({ "endpoint": "https://example.com/push", "p256dh": UA_PUBLIC, "auth": AUTH }),
        json!({ "endpoint": "https://FCM.googleapis.com/fcm/send/abc", "p256dh": UA_PUBLIC, "auth": AUTH }),
        json!(null),
    ] {
        assert!(!is_push_subscription(&bad), "{bad}");
    }
    assert!(!format!("{:?}", subscription()).contains("fcm/send"));
}

fn asking() -> PushPayload {
    push_payload(&session(json!({})), &PERMISSION, &PushDetail::Name)
}

/// are checked again at send: a stored address outside the allowlist is never called, and no redirect is followed
#[tokio::test]
async fn is_checked_again_at_send() {
    let folder = tempfile::tempdir().unwrap();
    let keys = keys_in(&folder);
    let service = Service::answering(201);
    let outside = Subscription { endpoint: Secret::from("https://attacker.example/x".to_owned()), ..subscription() };
    assert_eq!(send_push(&outside, &asking(), &keys, true, 0, &service).await.kind, PushKind::Refused);
    assert_eq!(service.sent.borrow().len(), 0);
    assert_eq!(send_push(&subscription(), &asking(), &keys, true, 0, &service).await, PushOutcome { kind: PushKind::Sent, status: Some(201) });
    let moved = Service::answering(302);
    assert_eq!(send_push(&subscription(), &asking(), &keys, true, 0, &moved).await.kind, PushKind::Failed);
    assert_eq!(moved.sent.borrow().len(), 1);
}

#[tokio::test]
async fn sends_the_message_as_the_push_service_reads_it() {
    let folder = tempfile::tempdir().unwrap();
    let keys = keys_in(&folder);
    let service = Service::answering(201);
    send_push(&subscription(), &asking(), &keys, false, 1_800_000_000_000, &service).await;
    assert_eq!(service.sent.borrow()[0].url.as_str(), ENDPOINT);
    let jwt = vapid_jwt(&keys, "https://fcm.googleapis.com", 1_800_000_000_000);
    assert_eq!(service.header(0, "authorization"), format!("vapid t={jwt}, k={}", keys.public_key));
    assert_eq!(service.header(0, "content-encoding"), "aes128gcm");
    assert_eq!(service.header(0, "content-type"), "application/octet-stream");
    assert_eq!(service.header(0, "ttl"), "86400");
    assert_eq!(service.header(0, "urgency"), "normal");
    // base64url of the SHA-256 of "s1", its first 32 characters
    assert_eq!(service.header(0, "topic"), "6LwWPILu4YczKIx9SsY22zpt6wE-8tN7");
}

#[tokio::test(start_paused = true)]
async fn gives_up_after_ten_seconds_without_an_answer() {
    struct Mute;
    impl PushWire for Mute {
        fn post(&self, _: WebRequest) -> LocalBoxFuture<'_, Result<WebAnswer, String>> {
            Box::pin(std::future::pending())
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let keys = keys_in(&folder);
    let before = tokio::time::Instant::now();
    assert_eq!(send_push(&subscription(), &asking(), &keys, true, 0, &Mute).await, PushOutcome { kind: PushKind::Failed, status: None });
    assert_eq!(before.elapsed().as_secs(), 10);
}

#[test]
fn may_be_read_by_node() {
    let payload = push_payload(&session(json!({ "title": "Été 🚀" })), &PERMISSION, &PushDetail::Full);
    let message = encrypt(serde_json::to_string(&payload).unwrap().as_bytes(), &subscription()).unwrap();
    // RFC 8291, the phone's side, written again with node:crypto
    let script = "
        const { createECDH, createDecipheriv, hkdfSync } = await import('node:crypto');
        const [body, secret, auth] = process.argv.slice(1).map((text) => Buffer.from(text, 'base64url'));
        const salt = body.subarray(0, 16), length = body[20], sender = body.subarray(21, 21 + length);
        const phone = createECDH('prime256v1'); phone.setPrivateKey(secret);
        const info = Buffer.concat([Buffer.from('WebPush: info\\0'), phone.getPublicKey(), sender]);
        const ikm = Buffer.from(hkdfSync('sha256', phone.computeSecret(sender), auth, info, 32));
        const key = (label, size) => Buffer.from(hkdfSync('sha256', ikm, salt, Buffer.from(`Content-Encoding: ${label}\\0`), size));
        const open = createDecipheriv('aes-128-gcm', key('aes128gcm', 16), key('nonce', 12));
        open.setAuthTag(body.subarray(-16));
        const plain = Buffer.concat([open.update(body.subarray(21 + length, -16)), open.final()]);
        process.stdout.write(plain.subarray(0, -1));
    ";
    let encode = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let printed = node(script, &[&encode(&message), UA_PRIVATE, AUTH]);
    assert_eq!(serde_json::from_slice::<PushPayload>(&printed).unwrap(), payload);
}

/// nobody while a page of this computer is in front and was touched in the last 2 minutes
#[test]
fn nobody_while_this_computer_is_in_use() {
    let now = 10_000_000;
    let both = ["a".to_owned(), "b".to_owned()];
    let page = |active, input_at| [PageState { device_id: None, active, input_at }];
    assert_eq!(push_recipients(&both, &page(true, now - 1000), now), Vec::<String>::new());
    assert_eq!(push_recipients(&both, &page(true, now - DESK_ACTIVE_MS - 1), now), both, "in front, but nobody touched it");
    assert_eq!(push_recipients(&both, &page(false, now), now), both, "touched, then left for another window");
}

/// every subscribed device but one that has Snowkite in front
#[test]
fn every_subscribed_device_but_one_that_has_snowkite_in_front() {
    let page = |id: &str, active| PageState { device_id: Some(id.to_owned()), active, input_at: 0 };
    let both = ["a".to_owned(), "b".to_owned()];
    assert_eq!(push_recipients(&both, &[page("a", true), page("b", false)], 10_000_000), ["b"]);
}

fn long_ask() -> shared::types::SessionInfo {
    session(json!({ "permissions": [super::prompt(json!({ "detail": format!("npm test {}", "x".repeat(300)) }))] }))
}

fn said(payload: &PushPayload) -> String {
    format!("{} {}", payload.title, payload.body)
}

/// discreet: nothing of the session
#[test]
fn discreet_says_nothing_of_the_session() {
    let said = said(&push_payload(&long_ask(), &PERMISSION, &PushDetail::Discreet));
    assert!(!said.contains("api-refactor") && !said.contains("npm"), "{said}");
}

/// name: which session, not what it does
#[test]
fn name_says_which_session_not_what_it_does() {
    let said = said(&push_payload(&long_ask(), &PERMISSION, &PushDetail::Name));
    assert!(said.contains("api-refactor") && !said.contains("npm"), "{said}");
}

/// full: the tool and a short line of it, bounded
#[test]
fn full_gives_the_tool_and_a_short_line_of_it() {
    let body = push_payload(&long_ask(), &PERMISSION, &PushDetail::Full).body;
    assert!(body.contains("Bash") && body.contains("npm test"), "{body}");
    assert!(body.encode_utf16().count() <= 120);
}

/// full: not the input of a tool whose input may hold anything
#[test]
fn full_leaves_the_input_of_another_tool_out() {
    let diary = session(json!({ "permissions": [super::prompt(json!({ "tool": "mcp__notes__save", "detail": "{\"content\": \"my diary\"}" }))] }));
    let body = push_payload(&diary, &PERMISSION, &PushDetail::Full).body;
    assert_eq!(body, "mcp__notes__save");
    assert_eq!(shown_detail(&permission(json!({ "tool": "mcp__notes__save" }))), "");
    assert_eq!(shown_detail(&permission(json!({}))), "npm test");
}

#[test]
fn full_says_the_question_the_end_of_the_turn_or_the_error() {
    let question = session(json!({ "permissions": [question()] }));
    assert_eq!(push_payload(&question, &AttentionKind::Question, &PushDetail::Full).body, "Which?");
    let done = session(json!({ "title": "", "permissions": [], "lastMessage": "Done,\n\n**all** green." }));
    let payload = push_payload(&done, &AttentionKind::Finished, &PushDetail::Full);
    assert!(payload.title.starts_with("api-refactor "), "an empty title gives the name: {}", payload.title);
    assert_eq!(payload.body, crate::sessions::activity::cut(&shared::lists::plain_formats::without_formats("Done,\n\n**all** green."), 120));
    let broke = session(json!({ "permissions": [], "error": "code 1" }));
    assert_eq!(push_payload(&broke, &AttentionKind::Error, &PushDetail::Full).body, "code 1");
}

/// carries the request "Refuser" answers for a permission only, never for a question
#[test]
fn carries_the_request_for_a_permission_only() {
    let asking = session(json!({}));
    assert_eq!(push_payload(&asking, &PERMISSION, &PushDetail::Discreet).request_id.as_deref(), Some("r1"));
    let question = session(json!({ "permissions": [question()] }));
    assert_eq!(push_payload(&question, &AttentionKind::Question, &PushDetail::Full).request_id, None);
    // a machine's permission is answered in the page only
    assert_eq!(push_payload(&session(json!({ "machine": "abcdefgh" })), &PERMISSION, &PushDetail::Full).request_id, None);
}

/// may be refused only while its request waits and is a yes or no
#[test]
fn may_be_refused_only_while_its_request_waits() {
    let asking = session(json!({}));
    assert!(deniable(Some(&asking), "r1"));
    assert!(!deniable(Some(&session(json!({ "permissions": [] }))), "r1"), "answered meanwhile");
    assert!(!deniable(Some(&session(json!({ "permissions": [question()] }))), "r1"));
    assert!(!deniable(None, "r1"));
}

#[test]
fn is_never_allowed_from_a_phone_when_it_asks_for_keys() {
    assert!(allowable(Some(&session(json!({}))), "r1"));
    assert!(allowable(Some(&session(json!({ "permissions": [super::prompt(json!({ "secrets": [] }))] }))), "r1"));
    for asked in [question(), super::prompt(json!({ "secrets": ["TOKEN"] })), super::prompt(json!({ "keys": { "stored": [] } }))] {
        assert!(!allowable(Some(&session(json!({ "permissions": [asked] }))), "r1"));
    }
    assert!(!allowable(Some(&session(json!({}))), "r2"));
}
