//! The old `devices.test.ts`

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value, json};
use shared::accounts::devices::{DEVICE_IDLE_MS, MAX_DEVICES, OFFER_TTL_MS, verification_code};
use shared::types::{ClientMessage, DeviceKind, DeviceVia, Secret};

use super::NONE;
use crate::devices::linked::device_scope::device_may;
use crate::devices::linked::devices::{
    CHALLENGE_TTL_MS, Claim, Devices, Link, MAX_LINK_MISSES, NewOffer, RateLimit, TOUCH_WRITE_MS, offer_url, parse_claim_input, parse_link_input, parse_trusted_input,
};
use crate::devices::push::apns::ApnsRegistration;

const VIA: DeviceVia = DeviceVia::Tailscale;
const PHONE: DeviceKind = DeviceKind::Mobile;
const LAPTOP: DeviceKind = DeviceKind::Computer;
const START: i64 = 1_800_000_000_000;

/// What the /link page does on the phone: a P-256 key its browser keeps, the public half exported.
struct Key {
    pair: EcdsaKeyPair,
    public: Value,
}

fn phone_key() -> Key {
    let random = SystemRandom::new();
    let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, document.as_ref(), &random).unwrap();
    let point = pair.public_key().as_ref();
    let public = json!({ "kty": "EC", "crv": "P-256", "x": B64.encode(&point[1..33]), "y": B64.encode(&point[33..]) });
    Key { pair, public }
}

fn sign(key: &Key, nonce: &str) -> String {
    B64.encode(key.pair.sign(&SystemRandom::new(), nonce.as_bytes()).unwrap())
}

fn proof(key: &Key, nonce: &str) -> String {
    format!("{nonce}.{}", sign(key, nonce))
}

fn random(bytes: usize) -> String {
    let mut drawn = vec![0; bytes];
    SystemRandom::new().fill(&mut drawn).unwrap();
    B64.encode(drawn)
}

struct Office {
    time: Rc<Cell<i64>>,
    forgotten: Rc<RefCell<Vec<String>>>,
    devices: Devices,
}

fn office_in(file: Option<PathBuf>) -> Office {
    let time = Rc::new(Cell::new(START));
    let forgotten = Rc::new(RefCell::new(Vec::new()));
    let (clock, gone) = (time.clone(), forgotten.clone());
    let devices = Devices::new(file, move || clock.get(), move |devices| gone.borrow_mut().extend(devices.iter().map(|device| device.id.clone())));
    Office { time, forgotten, devices }
}

fn office() -> Office {
    office_in(None)
}

fn later(office: &Office, ms: f64) {
    office.time.set(office.time.get() + ms as i64);
}

struct Asked {
    offer: NewOffer,
    key: Key,
    nonce: String,
    outcome: Link,
    request: String,
}

fn link_body(offer: &NewOffer, nonce: &str, name: &str, key: &Key) -> Value {
    json!({ "id": offer.id, "code": offer.code.expose(), "nonce": nonce, "name": name, "publicKey": key.public })
}

/// A request on an offer already made, sent through the door of `door`.
fn ask_on(devices: &Devices, offer: &NewOffer, door: DeviceKind) -> Link {
    devices.link(parse_link_input(&link_body(offer, &random(16), "Laptop", &phone_key())), &VIA, &door)
}

/// A phone's request on a fresh offer.
fn ask_as(devices: &Devices, name: &str, kind: DeviceKind) -> Asked {
    let offer = devices.create_offer(VIA, kind.clone()).unwrap();
    let key = phone_key();
    let nonce = random(16);
    let outcome = devices.link(parse_link_input(&link_body(&offer, &nonce, name, &key)), &VIA, &kind);
    let request = match &outcome {
        Link::Requested { request_id, .. } => request_id.clone(),
        _ => String::new(),
    };
    Asked { offer, key, nonce, outcome, request }
}

fn ask(devices: &Devices) -> Asked {
    ask_as(devices, "iPhone", PHONE)
}

fn claim(devices: &Devices, asked: &Asked) -> Claim {
    devices.claim(&asked.request, asked.offer.code.expose(), &VIA).unwrap()
}

struct Linked {
    key: Key,
    cookie: String,
    id: String,
}

/// A phone linked all the way: asked, approved on the desktop, its token taken.
fn linked_as(devices: &Devices, name: &str) -> Linked {
    let asked = ask_as(devices, name, PHONE);
    devices.decide(&asked.request, true);
    match claim(devices, &asked) {
        Claim::Linked { cookie, device } => Linked { key: asked.key, cookie: cookie.expose().to_owned(), id: device.id },
        other => panic!("{other:?}"),
    }
}

fn linked(devices: &Devices) -> Linked {
    linked_as(devices, "iPhone")
}

fn name_of(devices: &Devices, cookie: &str) -> Option<String> {
    devices.authenticate(cookie, &VIA).map(|device| device.name)
}

fn stored(file: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}

fn devices_file() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("devices.json");
    (folder, file)
}

fn push(endpoint: &str) -> Value {
    json!({ "endpoint": endpoint, "p256dh": "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4", "auth": "BTBZMqHH6r4Tts7J_aSIgg" })
}

const ENDPOINT: &str = "https://fcm.googleapis.com/fcm/send/abc";

fn subscription() -> crate::devices::push::web::Subscription {
    let raw = push(ENDPOINT);
    let field = |name: &str| Secret::from(raw[name].as_str().unwrap().to_owned());
    crate::devices::push::web::Subscription { endpoint: field("endpoint"), p256dh: field("p256dh"), auth: field("auth") }
}

fn registration() -> crate::devices::push::apns::ApnsRegistration {
    crate::devices::push::apns::ApnsRegistration { token: Secret::from("a".repeat(64)), sandbox: false }
}

fn push_targets(devices: &Devices) -> Vec<(String, Value)> {
    devices.push_targets().into_iter().map(|target| (target.device_id, serde_json::to_value(target.subscription).unwrap())).collect()
}

/// shows the desktop the code the phone computes, waits for its yes, then hands a token that opens the door
#[test]
fn links_a_phone_after_the_desktops_yes() {
    let Office { devices, .. } = office();
    let asked = ask(&devices);
    assert_eq!(devices.pairing().unwrap().request.unwrap().code, verification_code(asked.offer.code.expose(), &asked.nonce));
    assert!(matches!(claim(&devices, &asked), Claim::Pending));
    assert_eq!(devices.decide(&asked.request, true).as_deref(), Some("iPhone"));
    assert!(devices.pairing().unwrap().request.unwrap().approved);
    let Claim::Linked { cookie, .. } = claim(&devices, &asked) else { panic!("not linked") };
    assert_eq!(name_of(&devices, cookie.expose()).as_deref(), Some("iPhone"));
    // the token is handed once
    assert!(matches!(claim(&devices, &asked), Claim::Refused));
    assert_eq!(devices.pairing(), None);
}

/// cancels the request when a second phone uses the same offer, and links nobody
#[test]
fn cancels_when_a_second_phone_uses_the_offer() {
    let Office { devices, .. } = office();
    let asked = ask(&devices);
    assert!(matches!(ask_on(&devices, &asked.offer, PHONE), Link::Cancelled));
    assert_eq!(devices.pairing(), None);
    assert_eq!(devices.decide(&asked.request, true), None);
    assert!(matches!(claim(&devices, &asked), Claim::Cancelled));
    assert!(devices.list().is_empty());
}

/// does not burn the offer on a wrong code
#[test]
fn does_not_burn_the_offer_on_a_wrong_code() {
    let Office { devices, .. } = office();
    let offer = devices.create_offer(VIA, PHONE).unwrap();
    let body = link_body(&offer, &random(16), "iPhone", &phone_key());
    let mut wrong = body.clone();
    wrong["code"] = json!(random(32));
    assert!(matches!(devices.link(parse_link_input(&wrong), &VIA, &PHONE), Link::Refused));
    assert!(matches!(devices.link(parse_link_input(&body), &VIA, &PHONE), Link::Requested { .. }));
}

/// lets an offer expire after two minutes, scanned or not
#[test]
fn lets_an_offer_expire() {
    let office = office();
    let devices = &office.devices;
    let late = devices.create_offer(VIA, PHONE).unwrap();
    later(&office, OFFER_TTL_MS + 1.0);
    assert!(matches!(ask_on(devices, &late, PHONE), Link::Closed));
    let asked = ask(devices);
    later(&office, OFFER_TTL_MS + 1.0);
    assert_eq!(devices.decide(&asked.request, true), None);
    assert!(matches!(claim(devices, &asked), Claim::Expired));
    assert!(devices.list().is_empty());
}

/// cancels the offer at the 5th wrong try, and the next offer still links
#[test]
fn cancels_the_offer_at_the_fifth_wrong_try() {
    let Office { devices, .. } = office();
    let offer = devices.create_offer(VIA, PHONE).unwrap();
    let body = link_body(&offer, &random(16), "Stranger", &phone_key());
    let mut wrong = body.clone();
    wrong["code"] = json!(random(32));
    for _ in 1..MAX_LINK_MISSES {
        assert!(matches!(devices.link(parse_link_input(&wrong), &VIA, &PHONE), Link::Refused));
    }
    assert!(matches!(devices.link(None, &VIA, &PHONE), Link::Cancelled));
    assert!(matches!(devices.link(parse_link_input(&body), &VIA, &PHONE), Link::Closed));
    assert!(matches!(ask(&devices).outcome, Link::Requested { .. }));
}

/// tells the phone it was refused
#[test]
fn tells_the_phone_it_was_refused() {
    let Office { devices, .. } = office();
    let asked = ask(&devices);
    devices.decide(&asked.request, false);
    assert!(matches!(claim(&devices, &asked), Claim::Refused));
    assert!(devices.list().is_empty());
}

/// links ${MAX_DEVICES} devices at most
#[test]
fn links_no_more_than_the_maximum() {
    let Office { devices, .. } = office();
    for n in 0..MAX_DEVICES {
        linked_as(&devices, &format!("Phone {n}"));
    }
    assert!(devices.create_offer(VIA, PHONE).is_none());
    assert!(matches!(devices.link_trusted("Sixth".to_owned(), parsed_key(), VIA).unwrap(), Claim::Full));
    devices.revoke(&devices.list()[0].id).1.unwrap();
    assert!(devices.create_offer(VIA, PHONE).is_some());
}

fn parsed_key() -> crate::devices::linked::devices::DeviceKey {
    parse_trusted_input(&json!({ "name": "n", "publicKey": phone_key().public })).unwrap().1
}

/// takes only a name, a nonce and a P-256 point from the phone
#[test]
fn takes_only_a_name_a_nonce_and_a_point() {
    let public = phone_key().public;
    let input = json!({ "id": "A".repeat(12), "code": "B".repeat(43), "nonce": "C".repeat(22), "name": "iPhone", "publicKey": public });
    assert!(parse_link_input(&input).is_some());
    let with = |key: &str, value: Value| {
        let mut changed = input.clone();
        changed[key] = value;
        parse_link_input(&changed)
    };
    assert!(with("extra", json!(1)).is_none());
    assert!(with("name", json!("\u{7} ")).is_none());
    let mut off_curve = public.clone();
    off_curve["x"] = public["y"].clone();
    assert!(with("publicKey", off_curve).is_none());
    let mut other_curve = public.clone();
    other_curve["crv"] = json!("P-384");
    assert!(with("publicKey", other_curve).is_none());
    for (key, value) in [("id", "A".repeat(11)), ("code", "B".repeat(44)), ("nonce", "C".repeat(21)), ("nonce", "C".repeat(87)), ("code", "é".repeat(43))] {
        assert!(with(key, json!(value)).is_none(), "{key}");
    }
}

#[test]
fn takes_only_the_claim_and_the_trusted_name_and_key() {
    let claim = json!({ "requestId": "r".repeat(43), "code": "c".repeat(43) });
    assert!(parse_claim_input(&claim).is_some());
    for refused in [json!({ "requestId": "r".repeat(43) }), json!({ "requestId": "r".repeat(42), "code": "c".repeat(43) }), json!(null), json!([1, 2])] {
        assert!(parse_claim_input(&refused).is_none(), "{refused}");
    }
    let trusted = json!({ "name": " My  phone ", "publicKey": phone_key().public });
    assert_eq!(parse_trusted_input(&trusted).unwrap().0, "My phone");
    assert!(parse_trusted_input(&json!({ "name": "x", "publicKey": {}, })).is_none());
}

/// closes a computer offer to a phone, and a phone offer to a computer, without counting the try
#[test]
fn closes_an_offer_to_the_other_kind() {
    let Office { devices, .. } = office();
    let computer = devices.create_offer(VIA, LAPTOP).unwrap();
    assert!(!devices.offer_open(&VIA, &PHONE));
    for _ in 0..=MAX_LINK_MISSES {
        assert!(matches!(ask_on(&devices, &computer, PHONE), Link::Closed));
    }
    assert!(matches!(ask_on(&devices, &computer, LAPTOP), Link::Requested { .. }));
    let phone = devices.create_offer(VIA, PHONE).unwrap();
    assert!(!devices.offer_open(&VIA, &LAPTOP));
    assert!(matches!(ask_on(&devices, &phone, LAPTOP), Link::Closed));
    assert!(matches!(ask_on(&devices, &phone, PHONE), Link::Requested { .. }));
}

/// shows the kind of the offer, keeps it on the device, and reads it back after a restart
#[test]
fn keeps_the_kind_across_a_restart() {
    let (_folder, file) = devices_file();
    let devices = office_in(Some(file.clone())).devices;
    let asked = ask_as(&devices, "Laptop", LAPTOP);
    assert_eq!(devices.pairing().unwrap().kind, LAPTOP);
    devices.decide(&asked.request, true);
    assert!(matches!(claim(&devices, &asked), Claim::Linked { .. }));
    linked(&devices);
    let kinds = |devices: &Devices| devices.list().into_iter().map(|device| device.kind).collect::<Vec<_>>();
    assert_eq!(kinds(&devices), [LAPTOP, PHONE]);
    assert!(devices.computer(&devices.list()[0].id));
    assert!(!devices.computer(&devices.list()[1].id));
    let scopes: Vec<Value> = stored(&file)["devices"].as_array().unwrap().iter().map(|device| device["scope"].clone()).collect();
    assert_eq!(scopes, ["computer", "mobile"]);
    assert_eq!(kinds(&office_in(Some(file)).devices), [LAPTOP, PHONE]);
}

/// drops a stored device of a kind it does not know
#[test]
fn drops_a_stored_device_of_an_unknown_kind() {
    let (_folder, file) = devices_file();
    linked(&office_in(Some(file.clone())).devices);
    let mut device = stored(&file)["devices"][0].take();
    device["scope"] = json!("server");
    fs::write(&file, json!({ "devices": [device] }).to_string()).unwrap();
    assert!(office_in(Some(file)).devices.list().is_empty());
}

/// cancels a computer offer two requests used, and links nobody
#[test]
fn cancels_a_computer_offer_used_twice() {
    let Office { devices, .. } = office();
    let offer = devices.create_offer(VIA, LAPTOP).unwrap();
    assert!(matches!(ask_on(&devices, &offer, LAPTOP), Link::Requested { .. }));
    assert!(matches!(ask_on(&devices, &offer, LAPTOP), Link::Cancelled));
    assert_eq!(devices.pairing(), None);
    assert!(devices.list().is_empty());
}

/// gives a computer its own address to paste, the phone keeps /link
#[test]
fn gives_a_computer_its_own_address() {
    let url = |kind| offer_url("https://box.example.ts.net", &kind, "id", "code").expose().to_owned();
    assert_eq!(url(LAPTOP), "https://box.example.ts.net/computer#id.code");
    assert_eq!(url(PHONE), "https://box.example.ts.net/link#id.code");
}

/// keeps only the hash of its token, in a 0600 file, across a restart
#[test]
fn keeps_only_the_hash_of_its_token() {
    let (_folder, file) = devices_file();
    let cookie = linked(&office_in(Some(file.clone())).devices).cookie;
    let (id, token) = cookie.split_once('.').unwrap();
    assert!(!fs::read_to_string(&file).unwrap().contains(token));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert_eq!(name_of(&office_in(Some(file.clone())).devices, &cookie).as_deref(), Some("iPhone"));
    assert_eq!(name_of(&office_in(Some(file)).devices, &format!("{id}.{}", "x".repeat(43))), None);
}

#[test]
fn refuses_what_is_no_device_cookie() {
    let Office { devices, .. } = office();
    let cookie = linked(&devices).cookie;
    let (id, token) = cookie.split_once('.').unwrap();
    for refused in ["", ".", id, token, &format!("{token}.{id}"), &format!("{cookie}."), &format!("{id}..{token}"), &format!("{id}.é{token}")] {
        assert_eq!(name_of(&devices, refused), None, "{refused}");
    }
}

/// keeps its notifications’ subscription across a restart, and loses it with the device
#[test]
fn keeps_its_subscription_across_a_restart() {
    let (_folder, file) = devices_file();
    let phone = linked(&office_in(Some(file.clone())).devices);
    assert!(office_in(Some(file.clone())).devices.set_push(&phone.id, Some(subscription())).unwrap());
    let restarted = office_in(Some(file.clone())).devices;
    assert_eq!(restarted.authenticate(&phone.cookie, &VIA).map(|device| device.id), Some(phone.id.clone()), "still linked");
    assert_eq!(push_targets(&restarted), [(phone.id.clone(), push(ENDPOINT))]);
    assert!(restarted.list()[0].notifications);
    restarted.revoke(&phone.id).1.unwrap();
    assert!(push_targets(&office_in(Some(file)).devices).is_empty());
}

/// stays linked when its stored subscription is not valid, without it
#[test]
fn stays_linked_without_an_invalid_subscription() {
    let (_folder, file) = devices_file();
    let phone = linked(&office_in(Some(file.clone())).devices);
    let mut content = stored(&file);
    content["devices"][0]["push"] = json!({ "endpoint": "https://evil.example/x", "p256dh": "x", "auth": "y" });
    fs::write(&file, content.to_string()).unwrap();
    let restarted = office_in(Some(file)).devices;
    assert_eq!(restarted.authenticate(&phone.cookie, &VIA).map(|device| device.id), Some(phone.id));
    assert!(push_targets(&restarted).is_empty());
}

/// moves an unreadable devices file aside rather than writing over it
#[test]
fn moves_an_unreadable_file_aside() {
    let (folder, file) = devices_file();
    fs::write(&file, "{\"devices\": [{\"id\": \"abc").unwrap();
    let devices = office_in(Some(file)).devices;
    assert!(devices.list().is_empty());
    linked(&devices);
    let aside: Vec<PathBuf> =
        fs::read_dir(folder.path()).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.to_string_lossy().contains("devices.json.corrupt-")).collect();
    assert_eq!(aside.len(), 1);
    assert_eq!(fs::read_to_string(&aside[0]).unwrap(), "{\"devices\": [{\"id\": \"abc");
}

/// A file as another version of Snowkite may write it: what this one does not know stays.
#[test]
fn keeps_the_fields_it_does_not_know() {
    let (_folder, file) = devices_file();
    let phone = linked(&office_in(Some(file.clone())).devices);
    let mut content = stored(&file);
    content["devices"][0]["fromLater"] = json!({ "a": [1] });
    content["devices"][0]["publicKey"]["ext"] = json!(true);
    fs::write(&file, content.to_string()).unwrap();
    assert!(office_in(Some(file.clone())).devices.rename(&phone.id, "Renamed").unwrap());
    let device = &stored(&file)["devices"][0];
    assert_eq!((&device["name"], &device["fromLater"], &device["publicKey"]["ext"]), (&json!("Renamed"), &json!({ "a": [1] }), &json!(true)));
}

/// What today's server writes, read and written back by value.
#[test]
fn writes_the_devices_as_today() {
    let (_folder, file) = devices_file();
    let device = json!({
        "id": "A".repeat(12), "name": "iPhone", "tokenHash": "0".repeat(64), "publicKey": phone_key().public, "createdAt": START, "lastSeenAt": START,
        "lastAddress": "100.64.0.1", "scope": "mobile", "push": push(ENDPOINT), "apns": { "token": "a".repeat(64), "sandbox": true }, "activity": "b".repeat(64),
    });
    fs::write(&file, json!({ "devices": [device] }).to_string()).unwrap();
    let devices = office_in(Some(file.clone())).devices;
    assert!(devices.rename(&"A".repeat(12), "iPhone").unwrap());
    // a device linked before `via` existed came through Tailscale
    let mut expected = device;
    expected["via"] = json!("tailscale");
    assert_eq!(stored(&file), json!({ "devices": [expected] }));
}

#[test]
fn drops_a_stored_device_that_is_not_one() {
    let (_folder, file) = devices_file();
    linked(&office_in(Some(file.clone())).devices);
    let good = stored(&file)["devices"][0].take();
    for (field, value) in [
        ("id", json!("short")),
        ("name", json!(" spaced ")),
        ("tokenHash", json!("A".repeat(64))),
        ("publicKey", json!({ "kty": "EC" })),
        ("createdAt", json!("1")),
        ("lastSeenAt", json!(null)),
        ("lastAddress", json!(1)),
        ("via", json!("lan")),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        fs::write(&file, json!({ "devices": [bad] }).to_string()).unwrap();
        assert!(office_in(Some(file.clone())).devices.list().is_empty(), "{field}");
    }
    fs::write(&file, json!({ "devices": vec![good; MAX_DEVICES + 2] }).to_string()).unwrap();
    assert_eq!(office_in(Some(file)).devices.list().len(), MAX_DEVICES);
}

/// gives a subscription or an APNs token to one device only: the one that registered it last
#[test]
fn gives_a_subscription_to_one_device_only() {
    let Office { devices, .. } = office();
    let before = linked_as(&devices, "iPhone");
    let after = linked_as(&devices, "iPhone again");
    devices.set_push(&before.id, Some(subscription())).unwrap();
    devices.set_apns(&before.id, Some(registration())).unwrap();
    devices.set_push(&after.id, Some(subscription())).unwrap();
    devices.set_apns(&after.id, Some(registration())).unwrap();
    assert_eq!(push_targets(&devices), [(after.id.clone(), push(ENDPOINT))]);
    let apple: Vec<_> = devices.apns_targets().into_iter().map(|target| (target.device_id, target.registration, target.activity)).collect();
    assert_eq!(apple, [(after.id.clone(), registration(), None)]);
    assert!(!devices.push_on(&before.id));
    assert!(devices.push_on(&after.id));
}

#[test]
fn keeps_and_drops_what_the_push_services_say() {
    let Office { devices, .. } = office();
    let phone = linked(&devices);
    let activity = Secret::from("b".repeat(64));
    assert!(!devices.set_activity(&phone.id, Some(activity.clone())).unwrap(), "no app registered");
    assert!(!devices.set_push("nobody", None).unwrap());
    assert!(!devices.set_apns("nobody", None).unwrap());
    devices.set_apns(&phone.id, Some(registration())).unwrap();
    assert!(devices.set_activity(&phone.id, Some(activity.clone())).unwrap());
    assert_eq!(devices.apns_targets()[0].activity, Some(activity.clone()));
    // another activity was started meanwhile: the old one's end drops nothing
    devices.drop_activity(&phone.id, &"c".repeat(64));
    assert!(devices.apns_targets()[0].activity.is_some());
    devices.drop_activity(&phone.id, activity.expose());
    assert_eq!(devices.apns_targets()[0].activity, None);
    devices.set_activity(&phone.id, Some(activity)).unwrap();
    devices.drop_apns(&phone.id, "registered anew meanwhile");
    assert_eq!(devices.apns_targets().len(), 1);
    devices.drop_apns(&phone.id, &"a".repeat(64));
    assert!(devices.apns_targets().is_empty());
    assert!(!devices.push_on(&phone.id));
    devices.set_push(&phone.id, Some(subscription())).unwrap();
    devices.drop_push(&phone.id, "https://fcm.googleapis.com/fcm/send/newer");
    assert!(devices.push_on(&phone.id));
    devices.drop_push(&phone.id, ENDPOINT);
    assert!(!devices.push_on(&phone.id));
}

/// is unlinked after 30 days without a connection, each connection starting them again
#[test]
fn is_unlinked_after_thirty_idle_days() {
    let office = office();
    let devices = &office.devices;
    let phone = linked(devices);
    later(&office, DEVICE_IDLE_MS - 1000.0);
    devices.touch(&phone.id, "100.64.0.2");
    later(&office, DEVICE_IDLE_MS - 1000.0);
    assert!(name_of(devices, &phone.cookie).is_some());
    later(&office, 2000.0);
    assert_eq!(name_of(devices, &phone.cookie), None);
    assert!(devices.list().is_empty());
}

/// is refused at its proof once idle 30 days, even before any sweep, and its connections are to be closed
#[test]
fn is_refused_at_its_proof_once_idle() {
    let office = office();
    let devices = &office.devices;
    let phone = linked(devices);
    let nonce = devices.challenge(&phone.id);
    let proof = proof(&phone.key, &nonce);
    later(&office, DEVICE_IDLE_MS + 1.0);
    assert!(!devices.proof_valid(&phone.id, Some(&proof)));
    assert_eq!(*office.forgotten.borrow(), [phone.id]);
}

/// Closing its connections asks the devices again: that must not find them held.
#[test]
fn lets_the_closing_of_a_forgotten_device_ask_again() {
    let held: Rc<RefCell<Option<Rc<Devices>>>> = Rc::default();
    let seen = Rc::new(Cell::new(0));
    let time = Rc::new(Cell::new(START));
    let (clock, again, count) = (time.clone(), held.clone(), seen.clone());
    let devices = Rc::new(Devices::new(
        None,
        move || clock.get(),
        move |_| {
            let devices = again.borrow().clone().unwrap();
            count.set(devices.list().len() + 1);
            devices.pairing();
        },
    ));
    *held.borrow_mut() = Some(devices.clone());
    linked(&devices);
    time.set(START + DEVICE_IDLE_MS as i64 + 1);
    assert!(devices.list().is_empty());
    assert_eq!(seen.get(), 1);
    held.borrow_mut().take();
}

/// writes its connections once a minute at most
#[test]
fn writes_its_connections_once_a_minute() {
    let (_folder, file) = devices_file();
    let office = office_in(Some(file.clone()));
    let written = || stored(&file)["devices"][0]["lastAddress"].as_str().unwrap().to_owned();
    let id = linked(&office.devices).id;
    assert!(office.devices.touch(&id, "100.64.0.1"), "the first time");
    assert!(!office.devices.touch(&id, "100.64.0.2"));
    assert_eq!(written(), "100.64.0.1");
    later(&office, TOUCH_WRITE_MS as f64);
    office.devices.touch(&id, "100.64.0.3");
    assert_eq!(written(), "100.64.0.3");
    assert!(!office.devices.touch("nobody", "100.64.0.3"));
}

/// Puts a file where the folder of the devices file is: every write fails from then on.
fn break_writes(file: &Path) {
    let folder = file.parent().unwrap();
    fs::remove_dir_all(folder).unwrap();
    fs::write(folder, "").unwrap();
}

/// lets a device connect when its file cannot be written
#[test]
fn lets_a_device_connect_when_the_file_cannot_be_written() {
    let (folder, _) = devices_file();
    let file = folder.path().join("data").join("devices.json");
    let devices = office_in(Some(file.clone())).devices;
    let id = linked(&devices).id;
    break_writes(&file);
    assert!(devices.touch(&id, "100.64.0.1"));
}

#[test]
fn says_when_a_change_could_not_be_saved() {
    let (folder, _) = devices_file();
    let file = folder.path().join("data").join("devices.json");
    let office = office_in(Some(file.clone()));
    let devices = &office.devices;
    let phone = linked(devices);
    let asked = ask_as(devices, "iPad", PHONE);
    devices.decide(&asked.request, true);
    break_writes(&file);
    // a phone that never got its token takes no place
    assert!(devices.claim(&asked.request, asked.offer.code.expose(), &VIA).is_err());
    assert_eq!(devices.list().len(), 1);
    assert!(devices.link_trusted("Trusted".to_owned(), parsed_key(), VIA).is_err());
    assert_eq!(devices.list().len(), 1);
    assert!(devices.rename(&phone.id, "New").is_err());
    assert!(devices.set_push(&phone.id, Some(subscription())).is_err());
    assert!(devices.set_apns(&phone.id, Some(registration())).is_err());
    let (gone, saved) = devices.revoke(&phone.id);
    assert!(saved.is_err());
    assert_eq!(gone.map(|device| device.id), Some(phone.id.clone()), "told all the same, for its connections to be closed");
    assert_eq!(name_of(devices, &phone.cookie), None, "its token stops at once all the same");
}

#[test]
fn hands_over_every_device_it_unlinked_even_unsaved() {
    let (folder, _) = devices_file();
    let file = folder.path().join("data").join("devices.json");
    let devices = office_in(Some(file.clone())).devices;
    linked(&devices);
    break_writes(&file);
    let (gone, saved) = devices.revoke_all();
    assert_eq!((gone.len(), saved.is_err()), (1, true));
    assert!(devices.list().is_empty());
}

/// stops working at once when revoked, alone or with all the others
#[test]
fn stops_working_at_once_when_revoked() {
    let Office { devices, .. } = office();
    let first = linked_as(&devices, "iPhone");
    let second = linked_as(&devices, "iPad");
    assert_eq!(devices.revoke(&first.id).0.map(|device| device.name).as_deref(), Some("iPhone"));
    assert!(devices.revoke(&first.id).0.is_none());
    assert_eq!(name_of(&devices, &first.cookie), None);
    assert!(name_of(&devices, &second.cookie).is_some());
    assert_eq!(devices.revoke_all().0.len(), 1);
    assert_eq!(name_of(&devices, &second.cookie), None);
}

/// takes a fresh nonce signed by the device key, once
#[test]
fn takes_a_fresh_nonce_once() {
    let Office { devices, .. } = office();
    let phone = linked(&devices);
    let nonce = devices.challenge(&phone.id);
    let proof = proof(&phone.key, &nonce);
    assert!(devices.proof_valid(&phone.id, Some(&proof)));
    assert!(!devices.proof_valid(&phone.id, Some(&proof)));
}

/// refuses a signature by another key, a nonce of another device, and a stale nonce
#[test]
fn refuses_another_key_another_device_and_a_stale_nonce() {
    let office = office();
    let devices = &office.devices;
    let phone = linked_as(devices, "iPhone");
    let other = linked_as(devices, "iPad");
    let first = devices.challenge(&phone.id);
    assert!(!devices.proof_valid(&phone.id, Some(&proof(&phone_key(), &first))));
    // the nonce is used up either way
    assert!(!devices.proof_valid(&phone.id, Some(&proof(&phone.key, &first))));
    let theirs = devices.challenge(&other.id);
    assert!(!devices.proof_valid(&phone.id, Some(&proof(&phone.key, &theirs))));
    let stale = devices.challenge(&phone.id);
    later(&office, CHALLENGE_TTL_MS as f64 + 1.0);
    assert!(!devices.proof_valid(&phone.id, Some(&proof(&phone.key, &stale))));
}

#[test]
fn keeps_the_last_nonces_only_and_reads_no_other_shape() {
    let Office { devices, .. } = office();
    let phone = linked(&devices);
    let nonces: Vec<String> = (0..9).map(|_| devices.challenge(&phone.id)).collect();
    assert!(!devices.proof_valid(&phone.id, Some(&proof(&phone.key, &nonces[0]))));
    assert!(devices.proof_valid(&phone.id, Some(&proof(&phone.key, &nonces[1]))));
    let nonce = &nonces[2];
    for refused in [None, Some(""), Some(nonce.as_str()), Some(&format!("{}.x", proof(&phone.key, nonce)))] {
        assert!(!devices.proof_valid(&phone.id, refused), "{refused:?}");
    }
    assert!(devices.proof_valid(&phone.id, Some(&proof(&phone.key, nonce))));
}

#[test]
fn answers_a_claim_so_many_times_a_minute() {
    let office = office();
    let asked = ask(&office.devices);
    for _ in 0..120 {
        assert!(matches!(claim(&office.devices, &asked), Claim::Pending));
    }
    assert!(matches!(claim(&office.devices, &asked), Claim::Busy));
    later(&office, 60_000.0);
    assert!(matches!(claim(&office.devices, &asked), Claim::Pending));
}

/// lets 5 a minute in, then waits for the minute to pass
#[test]
fn lets_five_a_minute_in() {
    let now = Rc::new(Cell::new(0));
    let clock = now.clone();
    let mut limit = RateLimit::new(5, 60_000, Rc::new(move || clock.get()));
    for _ in 0..5 {
        assert!(limit.take());
    }
    assert!(!limit.take());
    now.set(60_000);
    assert!(limit.take());
}

/// is kept with the device, dropped when Apple no longer knows it, unless it changed meanwhile
#[test]
fn keeps_an_apns_registration_until_apple_no_longer_knows_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("devices.json");
    let open = || Devices::new(Some(file.clone()), || 1_000_000, |_| {});
    let devices = open();
    assert!(matches!(devices.link_trusted("iPhone".to_owned(), parsed_key(), DeviceVia::Tailscale).unwrap(), Claim::Linked { .. }));
    let id = devices.list()[0].id.clone();
    let token = "a".repeat(64);
    let registration = ApnsRegistration { token: Secret::from(token.clone()), sandbox: false };
    assert!(devices.set_apns(&id, Some(registration)).unwrap());
    assert!(devices.push_on(&id));
    let kept: Vec<(String, String)> = open().apns_targets().into_iter().map(|target| (target.device_id, target.registration.token.expose().to_owned())).collect();
    assert_eq!(kept, [(id.clone(), token.clone())]);
    devices.drop_apns(&id, &"b".repeat(64));
    assert_eq!(devices.apns_targets().len(), 1);
    devices.drop_apns(&id, &token);
    assert!(devices.apns_targets().is_empty());
    assert!(!devices.push_on(&id));
}

/// may be sent by a linked phone
#[test]
fn a_linked_phone_may_send_the_token_of_a_live_activity() {
    let message = ClientMessage::ApnsActivity { token: Some(Secret::from("ab".repeat(40))) };
    assert!(device_may(&message, &NONE, None));
}

/// is refused for a device unknown here
#[test]
fn refuses_the_activity_of_an_unknown_device() {
    let devices = Devices::new(None, || 1_000_000, |_| {});
    assert!(!devices.set_activity("nobody", Some(Secret::from("ab".repeat(40)))).unwrap());
}
