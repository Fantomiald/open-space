//! A phone, and another computer, linked under the Tailscale name. The devices themselves (signatures, offers, counted
//! tries) are devices/linked: here a fake of them, to see what the server asks of it and what it answers.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{DeviceKind, DevicePermissions, DeviceVia};

use super::*;
use crate::files::guard::paths::resolve_inside;
use crate::web::http::sides::{ClaimOutcome, Devices, LinkOutcome, MachineCaller, MachineFiles};
use crate::web::security::allow_phone;

const NAME: &str = "studio.tail0000aa.ts.net";
const ORIGIN_OF_PHONE: &str = "https://studio.tail0000aa.ts.net";

#[derive(Clone)]
struct Offer {
    id: String,
    code: String,
    kind: DeviceKind,
}

struct Linked {
    id: String,
    cookie: String,
    kind: DeviceKind,
}

#[derive(Default)]
struct Phones {
    next: Cell<u32>,
    offer: RefCell<Option<Offer>>,
    /// request id, code, kind, decided
    requests: RefCell<Vec<(String, String, DeviceKind, bool)>>,
    linked: RefCell<Vec<Linked>>,
    nonces: RefCell<Vec<(String, String)>>,
    /// the bodies `link` was given
    tried: RefCell<Vec<Value>>,
    /// session, request, whether it may be refused, whether it may be allowed
    asking: RefCell<Vec<(String, String, bool, bool)>>,
    denied: RefCell<Vec<String>>,
    allowed: RefCell<Vec<String>>,
    resubscribed: RefCell<Vec<Value>>,
}

impl Phones {
    fn number(&self) -> u32 {
        self.next.set(self.next.get() + 1);
        self.next.get()
    }

    fn offer(&self, kind: DeviceKind) -> Offer {
        let offer = Offer { id: format!("offer-{}", self.number()), code: "the-code".into(), kind };
        *self.offer.borrow_mut() = Some(offer.clone());
        offer
    }

    fn decide(&self, request_id: &str) {
        self.requests.borrow_mut().iter_mut().find(|request| request.0 == request_id).unwrap().3 = true;
    }

    fn add(&self, kind: DeviceKind) -> String {
        let id = format!("dev{}", self.number());
        let cookie = format!("{id}.token");
        self.linked.borrow_mut().push(Linked { id, cookie: cookie.clone(), kind });
        cookie
    }

    fn answer(&self, list: &RefCell<Vec<String>>, may: impl Fn(&(String, String, bool, bool)) -> bool, device: &str, session: &str, request: &str) -> bool {
        let mut asking = self.asking.borrow_mut();
        let Some(at) = asking.iter().position(|one| one.0 == session && one.1 == request && may(one)) else { return false };
        asking.remove(at);
        list.borrow_mut().push(format!("{device} {session} {request}"));
        true
    }
}

impl Devices for Phones {
    fn authenticate(&self, cookie: &str, _: DeviceVia) -> Option<String> {
        self.linked.borrow().iter().find(|device| device.cookie == cookie).map(|device| device.id.clone())
    }
    fn challenge(&self, device_id: &str) -> String {
        let nonce = format!("nonce{}", self.number());
        self.nonces.borrow_mut().push((device_id.to_owned(), nonce.clone()));
        nonce
    }
    fn proof_valid(&self, device_id: &str, proof: Option<&str>) -> bool {
        let Some((nonce, signed_by)) = proof.and_then(|proof| proof.split_once('.')) else { return false };
        let mut nonces = self.nonces.borrow_mut();
        let Some(at) = nonces.iter().position(|(device, given)| device == device_id && given == nonce) else { return false };
        nonces.remove(at);
        signed_by == device_id
    }
    fn computer(&self, device_id: &str) -> bool {
        self.linked.borrow().iter().any(|device| device.id == device_id && device.kind == DeviceKind::Computer)
    }
    fn offer_open(&self, _: DeviceVia, kind: DeviceKind) -> bool {
        self.offer.borrow().as_ref().is_some_and(|offer| offer.kind == kind)
    }
    fn link(&self, body: Value, _: DeviceVia, kind: DeviceKind) -> LocalBoxFuture<'static, LinkOutcome> {
        self.tried.borrow_mut().push(body.clone());
        let offer = self.offer.borrow().clone();
        let outcome = match offer {
            Some(offer) if body["id"] == offer.id.as_str() && body["code"] == offer.code.as_str() => {
                let request_id = format!("request-{}", self.number());
                self.requests.borrow_mut().push((request_id.clone(), offer.code, kind, false));
                LinkOutcome::Requested { request_id }
            }
            _ => LinkOutcome::Refused,
        };
        Box::pin(async move { outcome })
    }
    fn claim(&self, body: &Value, _: DeviceVia) -> Option<ClaimOutcome> {
        let (request_id, code) = (body["requestId"].as_str()?, body["code"].as_str()?);
        let found = self.requests.borrow().iter().find(|request| request.0 == request_id && request.1 == code).map(|request| (request.2.clone(), request.3));
        Some(match found {
            Some((kind, true)) => ClaimOutcome::Linked { cookie: Secret::from(self.add(kind)) },
            Some(_) => ClaimOutcome::Pending,
            None if request_id == "busy" => ClaimOutcome::Busy,
            None => ClaimOutcome::Expired,
        })
    }
    fn trusted(&self, login: &str) -> bool {
        login.eq_ignore_ascii_case("me@example.com")
    }
    fn link_trusted(&self, body: &Value, _: DeviceVia) -> Option<ClaimOutcome> {
        (body.as_object()?.len() == 2 && body["name"].is_string()).then(|| ClaimOutcome::Linked { cookie: Secret::from(self.add(DeviceKind::Mobile)) })
    }
    fn deny(&self, device_id: &str, session_id: &str, request_id: &str, _: &str) -> bool {
        self.answer(&self.denied, |one| one.2, device_id, session_id, request_id)
    }
    fn allow(&self, device_id: &str, session_id: &str, request_id: &str, _: &str) -> bool {
        self.answer(&self.allowed, |one| one.3, device_id, session_id, request_id)
    }
    fn resubscribe(&self, _: &str, subscription: &Value) -> bool {
        let known = subscription.is_null() || subscription["endpoint"].is_string();
        if known {
            self.resubscribed.borrow_mut().push(subscription.clone());
        }
        known
    }
}

/// Tells what it was told of the caller.
struct Told;

impl MachineFiles for Told {
    fn serve(&self, _: hyper::Request<hyper::body::Incoming>, _: url::Url, may: MachineCaller) -> LocalBoxFuture<'static, hyper::Response<crate::web::http::Body>> {
        Box::pin(async move { crate::web::http::reply::json(hyper::StatusCode::OK, &json!({ "files": may.files, "ownPage": may.own_page })) })
    }
}

struct Phone {
    site: Site,
    phones: Rc<Phones>,
    /// what Settings > Devices lets phones do, changed by a test as the desktop would
    permissions: Rc<RefCell<DevicePermissions>>,
    /// what the explorer was asked, `from_device` each time
    explorers: Rc<RefCell<Vec<bool>>>,
}

fn defaults() -> DevicePermissions {
    DevicePermissions { notes: true, files: false, branches: false, triggers: false, preferences: false, full: false }
}

async fn phone() -> Phone {
    let phones = Rc::new(Phones::default());
    let permissions = Rc::new(RefCell::new(defaults()));
    let explorers = Rc::new(RefCell::new(Vec::new()));
    let (given, asked, seen) = (phones.clone(), permissions.clone(), explorers.clone());
    let site = site(move |options, base, _| {
        for (file, content) in [
            ("photo.png", "png"),
            ("sw.js", "self.addEventListener(\"fetch\", () => {});"),
            ("manifest.webmanifest", "{\"name\":\"Snowkite\"}"),
            ("link.html", "<!doctype html>link"),
        ] {
            put(base.join("dist").join(file), content);
        }
        allow_phone(&mut options.policy.borrow_mut(), NAME);
        options.devices = Some(given);
        options.device_permissions = Some(Box::new(move || asked.borrow().clone()));
        options.machine_files = Some(Rc::new(Told));
        let dist = base.join("dist");
        options.session_file = Some(Box::new(move |session, relative, from_device| {
            seen.borrow_mut().push(from_device);
            (session == "s1").then(|| resolve_inside(&dist, relative)).flatten()
        }));
        options.mcp = Some(Rc::new(super::agents::McpFake::default()));
    })
    .await;
    Phone { site, phones, permissions, explorers }
}

impl Phone {
    /// A request as `tailscale serve` hands it over: the phone's name as Host.
    async fn request(&self, method: &str, target: &str, headers: &[(&str, &str)], body: &str) -> Answer {
        let mut all = vec![("Host", NAME)];
        all.extend_from_slice(headers);
        send(self.site.port, method, target, &all, body.as_bytes()).await
    }

    async fn post_json(&self, target: &str, body: Value, cookie: &str) -> Answer {
        let mut headers = vec![("Origin", ORIGIN_OF_PHONE), ("Content-Type", "application/json")];
        if !cookie.is_empty() {
            headers.push(("Cookie", cookie));
        }
        self.request("POST", target, &headers, &body.to_string()).await
    }

    async fn socket(&self, cookie: &str, proof: &str) -> Result<(), u16> {
        let path = if proof.is_empty() { "/ws".to_owned() } else { format!("/ws?proof={proof}") };
        open_socket(self.site.port, &path, &[("Host", NAME), ("Origin", ORIGIN_OF_PHONE), ("Cookie", cookie)]).await.map(drop)
    }

    /// what the page does before each WebSocket: a nonce asked with the cookie, signed by the device
    async fn proof(&self, cookie: &str) -> String {
        let nonce = self.post_json("/device/challenge", json!({}), cookie).await.json()["nonce"].as_str().unwrap().to_owned();
        let device = cookie.trim_start_matches("os_device=").split('.').next().unwrap().to_owned();
        format!("{nonce}.{device}")
    }

    /// Links a device of that kind the long way; its cookie.
    async fn link(&self, kind: DeviceKind) -> String {
        let offer = self.phones.offer(kind.clone());
        let path = if kind == DeviceKind::Computer { "/link/computer" } else { "/link" };
        let asked = self.post_json(path, json!({ "id": offer.id, "code": offer.code }), "").await.json()["requestId"].as_str().unwrap().to_owned();
        self.phones.decide(&asked);
        let claimed = self.post_json("/link/claim", json!({ "requestId": asked, "code": offer.code }), "").await;
        cookie_of(&claimed)
    }
}

fn cookie_of(answer: &Answer) -> String {
    let set = answer.all("set-cookie").into_iter().find(|cookie| cookie.starts_with("os_device=")).expect("a device cookie");
    set.split(';').next().unwrap().to_owned()
}

/// links a device of the computer's own Tailscale account at once, and nobody else's
#[tokio::test]
async fn links_a_device_of_the_own_account_at_once() {
    local(async {
        let phone = phone().await;
        let body = json!({ "name": "iPhone", "publicKey": {} }).to_string();
        let asking = async |login: &str, body: &str| {
            let mut headers = vec![("Origin", ORIGIN_OF_PHONE), ("Content-Type", "application/json")];
            if !login.is_empty() {
                headers.push(("Tailscale-User-Login", login));
            }
            phone.request("POST", "/link/tailscale", &headers, body).await
        };
        assert_eq!(asking("", &body).await.status, 403);
        assert_eq!(asking("friend@example.com", &body).await.status, 403);
        let linked = asking("Me@example.com", &body).await;
        assert_eq!((linked.status, linked.json()), (200, json!({ "linked": true })));
        assert!(cookie_of(&linked).starts_with("os_device="));
        assert!(linked.all("set-cookie").iter().any(|cookie| cookie.starts_with("poste_session=; ")), "the master cookie goes");
        for refused in ["{}", "not json", "[1,2]"] {
            assert_eq!(asking("me@example.com", refused).await.status, 400, "{refused}");
        }
    })
    .await;
}

/// links through /link once the desktop says yes, and lets its WebSocket in with a fresh proof only
#[tokio::test]
async fn links_through_the_link_page() {
    local(async {
        let phone = phone().await;
        let offer = phone.phones.offer(DeviceKind::Mobile);
        let asked = phone.post_json("/link", json!({ "id": offer.id, "code": offer.code }), "").await;
        assert_eq!((asked.status, asked.header("referrer-policy")), (200, "no-referrer"));
        let request_id = asked.json()["requestId"].as_str().unwrap().to_owned();
        let claim = async || phone.post_json("/link/claim", json!({ "requestId": request_id, "code": offer.code }), "").await;
        let pending = claim().await;
        assert_eq!((pending.status, pending.json()), (202, json!({ "pending": true })));
        phone.phones.decide(&request_id);
        let claimed = claim().await;
        assert_eq!(claimed.status, 200);
        let set = claimed.all("set-cookie")[0].to_owned();
        assert!(set.contains("HttpOnly; Secure; SameSite=Strict"), "{set}");
        let cookie = cookie_of(&claimed);

        assert_eq!(phone.socket(&cookie, "").await, Err(403));
        let fresh = phone.proof(&cookie).await;
        assert_eq!(phone.socket(&cookie, &fresh).await, Ok(()));
        assert_eq!(phone.socket(&cookie, &fresh).await, Err(403));

        let busy = phone.post_json("/link/claim", json!({ "requestId": "busy", "code": "x" }), "").await;
        assert_eq!((busy.status, busy.header("retry-after")), (429, "60"));
        let gone = phone.post_json("/link/claim", json!({ "requestId": "old", "code": "x" }), "").await;
        assert_eq!((gone.status, gone.json()), (403, json!({ "reason": "expired" })));
        assert_eq!(phone.post_json("/link/claim", json!({}), "").await.status, 400);
    })
    .await;
}

/// shows a session’s files to a linked phone only while the desktop lets phones read them
#[tokio::test]
async fn shows_files_while_phones_may_read_them() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Mobile).await;
        let photo = async || phone.request("GET", "/files/s1/photo.png", &[("Cookie", &cookie)], "").await.status;
        assert_eq!(photo().await, 404);
        phone.permissions.borrow_mut().files = true;
        assert_eq!(photo().await, 200);
        phone.permissions.borrow_mut().files = false;
        assert_eq!(photo().await, 404, "switched off again: the next request is refused");
        phone.permissions.borrow_mut().full = true;
        assert_eq!(photo().await, 200, "full access reads them too");
        assert_eq!(*phone.explorers.borrow(), [true, false], "its explorer is the computer’s with full access only");
    })
    .await;
}

/// asks who is there before the files of a machine, and gives a phone its files under the files permission only
#[tokio::test]
async fn asks_who_is_there_before_a_machines_files() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Mobile).await;
        let target = "/machines/abcd1234/files/s1/photo.png";
        assert_eq!(phone.request("GET", target, &[], "").await.status, 401);
        let told = async |origin: &str| {
            let mut headers = vec![("Cookie", cookie.as_str())];
            if !origin.is_empty() {
                headers.push(("Origin", origin));
            }
            phone.request("GET", target, &headers, "").await.json()
        };
        assert_eq!(told("").await, json!({ "files": false, "ownPage": false }));
        assert_eq!(told(ORIGIN_OF_PHONE).await, json!({ "files": false, "ownPage": true }));
        assert_eq!(told("https://evil.example").await, json!({ "files": false, "ownPage": false }));
        for full in [false, true] {
            *phone.permissions.borrow_mut() = DevicePermissions { files: !full, full, ..defaults() };
            assert_eq!(told("").await, json!({ "files": true, "ownPage": false }));
        }
    })
    .await;
}

/// Refuse and Allow, which differ only by their address.
async fn answers_from_a_notification(path: &str) {
    let phone = phone().await;
    let cookie = phone.link(DeviceKind::Mobile).await;
    let other = phone.link(DeviceKind::Mobile).await;
    // "s1" may be refused and allowed, "question" neither, "keys" refused only
    for (session, denies, allows) in [("s1", true, true), ("question", false, false), ("keys", true, false)] {
        phone.phones.asking.borrow_mut().push((session.into(), "r1".into(), denies, allows));
    }
    let answer = async |body: Value, from: &str| phone.post_json(path, body, from).await.status;
    let asked = |session: &str, proof: String| json!({ "sessionId": session, "requestId": "r1", "proof": proof });

    assert_eq!(answer(asked("s1", phone.proof(&cookie).await), "").await, 401, "no cookie: nothing said of the session");
    assert_eq!(answer(json!({ "sessionId": "s1", "requestId": "r1" }), &cookie).await, 401, "no proof");
    let used = phone.proof(&cookie).await;
    assert_eq!(answer(asked("s9", used.clone()), &cookie).await, 409);
    assert_eq!(answer(asked("s1", used), &cookie).await, 401, "a proof used once already");
    let unsigned = phone.proof(&cookie).await.split('.').next().unwrap().to_owned() + ".nobody";
    assert_eq!(answer(asked("s1", unsigned), &cookie).await, 401, "not signed by its key");
    assert_eq!(answer(asked("s1", phone.proof(&other).await), &cookie).await, 401, "the other phone’s proof under this cookie");
    let mut decision = asked("s1", phone.proof(&cookie).await);
    decision["decision"] = "always".into();
    assert_eq!(answer(decision, &cookie).await, 400, "it takes no decision");
    for bad in [json!("s 1"), json!(1), json!(""), json!("s".repeat(101))] {
        let body = json!({ "sessionId": bad, "requestId": "r1", "proof": phone.proof(&cookie).await });
        assert_eq!(answer(body, &cookie).await, 400, "{bad}");
    }
    assert_eq!(answer(asked("question", phone.proof(&cookie).await), &cookie).await, 409, "a question is not answered this way");
    if path == "/device/allow" {
        assert_eq!(answer(asked("keys", phone.proof(&cookie).await), &cookie).await, 409, "keys are answered on the computer");
    }
    assert!(phone.phones.denied.borrow().is_empty() && phone.phones.allowed.borrow().is_empty());

    assert_eq!(answer(asked("s1", phone.proof(&cookie).await), &cookie).await, 204);
    let (done, never) = if path == "/device/allow" { (&phone.phones.allowed, &phone.phones.denied) } else { (&phone.phones.denied, &phone.phones.allowed) };
    assert_eq!(done.borrow().len(), 1);
    assert!(done.borrow()[0].ends_with(" s1 r1"));
    assert!(never.borrow().is_empty(), "never the other answer");
    assert_eq!(answer(asked("s1", phone.proof(&cookie).await), &cookie).await, 409, "already answered");
}

/// denies a permission from a notification with the device’s cookie and a fresh proof only, and never allows
#[tokio::test]
async fn denies_from_a_notification() {
    local(answers_from_a_notification("/device/deny")).await;
}

/// allows a permission from the Live Activity with the device’s cookie and a fresh proof only, once, never one asking for keys
#[tokio::test]
async fn allows_from_the_live_activity() {
    local(answers_from_a_notification("/device/allow")).await;
}

#[tokio::test]
async fn takes_a_new_subscription_of_a_phone() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Mobile).await;
        let push = async |mut body: Value| {
            body["proof"] = phone.proof(&cookie).await.into();
            phone.post_json("/device/push", body, &cookie).await.status
        };
        assert_eq!(push(json!({ "subscription": null })).await, 204);
        assert_eq!(push(json!({ "subscription": { "endpoint": "https://push.example" } })).await, 204);
        assert_eq!(push(json!({ "subscription": "junk" })).await, 400);
        assert_eq!(push(json!({})).await, 400);
        assert_eq!(push(json!({ "other": 1 })).await, 400);
        assert_eq!(push(json!({ "subscription": null, "more": 1 })).await, 400);
        assert_eq!(phone.phones.resubscribed.borrow().len(), 2);
    })
    .await;
}

#[tokio::test]
async fn serves_the_link_page_and_keeps_its_endpoints_short() {
    local(async {
        let phone = phone().await;
        let page = phone.request("GET", "/link", &[], "").await;
        assert_eq!((page.status, page.header("cache-control"), page.header("x-frame-options")), (200, "no-cache", "DENY"));
        assert!(page.header("content-security-policy").starts_with("default-src 'none'; script-src 'self'"));
        phone.phones.offer(DeviceKind::Mobile);
        // only from the page itself
        let json_of = ("Content-Type", "application/json");
        assert_eq!(phone.request("POST", "/link", &[json_of, ("Origin", "https://evil.example")], "{}").await.status, 403);
        assert_eq!(phone.request("POST", "/link", &[json_of], "{}").await.status, 403);
        // under this computer's own names there is no linking
        assert_eq!(phone.site.post("/link", &[json_of, ("Origin", &phone.site.origin())], "{}").await.status, 404);
        assert!(phone.phones.tried.borrow().is_empty());
        // declared too long: not read, and taken for no JSON, a wrong try like any other
        let long = phone.request("POST", "/link", &[json_of, ("Origin", ORIGIN_OF_PHONE), ("Content-Length", "5000")], "").await;
        assert_eq!(long.status, 403);
        assert_eq!(*phone.phones.tried.borrow(), [Value::Null]);
        // too long without saying so: cut off, and no try counted
        let chunk = "c".repeat(5000);
        let chunked = format!("POST /link HTTP/1.1\r\nHost: {NAME}\r\nOrigin: {ORIGIN_OF_PHONE}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{chunk}\r\n0\r\n\r\n", chunk.len());
        assert_eq!(super::raw(phone.site.port, chunked.as_bytes()).await.status, 413);
        assert_eq!(phone.phones.tried.borrow().len(), 1);
        assert_eq!(phone.request("GET", "/link/claim", &[], "").await.status, 404);
        assert_eq!(phone.post_json("/device/other", json!({}), "").await.status, 404);
    })
    .await;
}

/// hands the installed app its worker and manifest with the device cookie only, always asked again
#[tokio::test]
async fn hands_the_installed_app_its_worker() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Mobile).await;
        for (target, kind) in [("/sw.js", "text/javascript"), ("/manifest.webmanifest", "application/manifest+json")] {
            assert_eq!(phone.request("GET", target, &[], "").await.status, 401, "{target} without a cookie");
            let linked = phone.request("GET", target, &[("Cookie", &cookie)], "").await;
            assert_eq!((linked.status, linked.header("content-type").split(';').next().unwrap(), linked.header("cache-control")), (200, kind, "no-cache"), "{target}");
        }
        fs::remove_file(phone.site.base().join("dist/sw.js")).unwrap();
        assert_eq!(phone.request("GET", "/sw.js", &[("Cookie", &cookie)], "").await.status, 404, "never the shell in its place");
    })
    .await;
}

/// never answers the MCP server under the phone's name, even with a good key
#[tokio::test]
async fn never_answers_mcp_to_a_phone() {
    local(async {
        let phone = phone().await;
        for target in [format!("/mcp/external/{}", "k".repeat(43)), "/mcp/s1/key-of-s1".into()] {
            assert_eq!(phone.request("POST", &target, &[("Content-Type", "application/json")], "{}").await.status, 404, "{target}");
        }
    })
    .await;
}

/// shuts a revoked device out
#[tokio::test]
async fn shuts_a_revoked_device_out() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Mobile).await;
        let before = phone.proof(&cookie).await;
        phone.phones.linked.borrow_mut().clear();
        assert_eq!(phone.socket(&cookie, &before).await, Err(403));
        assert_eq!(phone.post_json("/device/challenge", json!({}), &cookie).await.status, 401);
    })
    .await;
}

/// refuses the master cookie and its /pair link there, and sends a phone linked the old way to /link
#[tokio::test]
async fn refuses_the_master_cookie_on_the_phone() {
    local(async {
        let phone = phone().await;
        let master = format!("poste_session={SECRET}");
        assert_eq!(phone.socket(&master, "").await, Err(403));
        assert_eq!(phone.request("GET", &format!("/pair?secret={SECRET}"), &[], "").await.status, 403);
        let page = phone.request("GET", "/", &[("Cookie", &master)], "").await;
        assert_eq!((page.status, page.header("location")), (303, "/link?reason=old"));
        assert!(page.header("set-cookie").starts_with("poste_session=; ") && page.header("set-cookie").contains("Max-Age=0"));
        let stranger = phone.request("GET", "/", &[], "").await;
        assert_eq!((stranger.status, stranger.header("location"), stranger.header("set-cookie")), (303, "/link", ""));
    })
    .await;
}

/// answers /link with no offer open at once, and counts none of it against the next offer
#[tokio::test]
async fn counts_nothing_without_an_offer() {
    local(async {
        let phone = phone().await;
        for _ in 0..10 {
            assert_eq!(phone.post_json("/link", json!({ "id": "A", "code": "B" }), "").await.status, 404);
        }
        assert!(phone.phones.tried.borrow().is_empty());
        let offer = phone.phones.offer(DeviceKind::Mobile);
        assert_eq!(phone.post_json("/link", json!({ "id": offer.id, "code": offer.code }), "").await.status, 200);
        // with an offer open, what is no JSON is a try too
        let headers = [("Origin", ORIGIN_OF_PHONE), ("Content-Type", "text/plain")];
        let answer = phone.request("POST", "/link", &headers, "junk").await;
        assert_eq!((answer.status, answer.json()), (403, json!({ "reason": "refused" })));
        assert_eq!(phone.phones.tried.borrow()[1], Value::Null);
    })
    .await;
}

/// opens a computer offer on /link/computer alone, and a phone offer everywhere but there
#[tokio::test]
async fn opens_each_offer_on_its_own_path() {
    local(async {
        let phone = phone().await;
        let offer = phone.phones.offer(DeviceKind::Computer);
        let body = json!({ "id": offer.id, "code": offer.code });
        assert_eq!(phone.post_json("/link", body.clone(), "").await.status, 404);
        assert_eq!(phone.request("GET", "/link/computer", &[], "").await.status, 404);
        assert_eq!(phone.post_json("/link/computer", body, "").await.status, 200);
        let offer = phone.phones.offer(DeviceKind::Mobile);
        let body = json!({ "id": offer.id, "code": offer.code });
        assert_eq!(phone.post_json("/link/computer", body.clone(), "").await.status, 404);
        assert_eq!(phone.post_json("/link", body, "").await.status, 200);
        assert_eq!(phone.post_json("/link/other", json!({}), "").await.status, 303, "an address of no offer is the page's");
    })
    .await;
}

/// lets a linked computer read a session’s files whatever the phones may do, and none of the phones’ endpoints
#[tokio::test]
async fn lets_a_linked_computer_read_the_files() {
    local(async {
        let phone = phone().await;
        let cookie = phone.link(DeviceKind::Computer).await;
        let proof = phone.proof(&cookie).await;
        assert_eq!(phone.socket(&cookie, &proof).await, Ok(()));
        for full in [false, true] {
            phone.permissions.borrow_mut().full = full;
            assert_eq!(phone.request("GET", "/files/s1/photo.png", &[("Cookie", &cookie)], "").await.status, 200);
        }
        assert_eq!(*phone.explorers.borrow(), [true, true], "never Snowkite’s own files, the phones’ full access or not");
        // no chains: a linked computer reaches none of this computer's machines
        assert_eq!(phone.request("GET", "/machines/abcd1234/files/s1/photo.png", &[("Cookie", &cookie)], "").await.status, 404);
        phone.phones.asking.borrow_mut().push(("s1".into(), "r1".into(), true, true));
        for path in ["/device/deny", "/device/allow"] {
            let body = json!({ "sessionId": "s1", "requestId": "r1", "proof": phone.proof(&cookie).await });
            assert_eq!(phone.post_json(path, body, &cookie).await.status, 403, "{path}");
        }
        let body = json!({ "subscription": null, "proof": phone.proof(&cookie).await });
        assert_eq!(phone.post_json("/device/push", body, &cookie).await.status, 403);
        assert!(phone.phones.denied.borrow().is_empty() && phone.phones.allowed.borrow().is_empty() && phone.phones.resubscribed.borrow().is_empty());
        assert_eq!(phone.post_json("/transcribe?locale=fr-FR", json!({}), &cookie).await.status, 403);
    })
    .await;
}

/// takes a wallpaper from a phone with full access only, and shows none to a linked computer
#[tokio::test]
async fn takes_a_wallpaper_from_a_phone_with_full_access_only() {
    local(async {
        for (kind, sent, shown) in [(DeviceKind::Mobile, [403, 415], 200), (DeviceKind::Computer, [403, 403], 404)] {
            let phone = phone().await;
            let id = "0123456789abcdef.png";
            put(phone.site.base().join("wallpapers").join(id), "png");
            let cookie = phone.link(kind).await;
            for (full, status) in [false, true].into_iter().zip(sent) {
                phone.permissions.borrow_mut().full = full;
                let answer = phone.request("POST", "/wallpapers", &[("Cookie", &cookie), ("Origin", ORIGIN_OF_PHONE)], "no picture").await;
                assert_eq!(answer.status, status, "full: {full}");
            }
            assert_eq!(phone.request("GET", &format!("/wallpapers/{id}"), &[("Cookie", &cookie)], "").await.status, shown);
        }
    })
    .await;
}
