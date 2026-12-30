//! A phone linking itself, under the phone's Tailscale name only and from the /link page only (its Origin); another
//! computer links the same way, through POST /link/computer and /link/claim: GET /link, the page (no cookie needed);
//! POST /link, its request on the offer scanned; POST /link/claim, asked until the desktop decides, which hands it its
//! device cookie; POST /device/challenge, the nonce a linked device signs before each WebSocket. Bodies are short JSON,
//! checked field by field by the devices, wrong tries counted per offer, a request's claims bounded.

use hyper::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY, RETRY_AFTER, SET_COOKIE, X_FRAME_OPTIONS};
use hyper::{Response, StatusCode};
use serde_json::{Value, json};
use shared::lists::js::is_id;
use shared::types::{DeviceKind, Secret};

use super::served::{self, LINK_CSP};
use super::sides::{ClaimOutcome, Devices, LinkOutcome};
use super::{Body, Call, Handled, Server, Stop, reply};
use crate::base::json;
use crate::files::guard::paths::resolve_inside;
use crate::web::security::{CLEARED_SESSION_COOKIE, Principal, client_address, device_cookie, via_of};

/// What the /link endpoints take: a few short fields.
const MAX_LINK_BODY: usize = 4096;

/// Sent with every answer of these addresses.
fn private(mut response: Response<Body>) -> Response<Body> {
    reply::set(&mut response, REFERRER_POLICY, "no-referrer");
    response
}

fn status(status: StatusCode) -> Handled {
    Ok(private(reply::empty(status)))
}

fn sent(status: StatusCode, value: &Value) -> Handled {
    Ok(private(reply::json(status, value)))
}

/// The device's cookie; the master cookie an older link gave this phone goes: it is no longer good here.
fn linked(cookie: &Secret) -> Handled {
    let mut response = private(reply::json(StatusCode::OK, &json!({ "linked": true })));
    for value in [device_cookie(cookie.expose()).expose(), CLEARED_SESSION_COOKIE] {
        if let Ok(value) = value.parse() {
            response.headers_mut().append(SET_COOKIE, value);
        }
    }
    Ok(response)
}

fn claimed(outcome: ClaimOutcome) -> Handled {
    let reason = match outcome {
        ClaimOutcome::Pending => return sent(StatusCode::ACCEPTED, &json!({ "pending": true })),
        ClaimOutcome::Busy => return Ok(private(reply::headers(reply::empty(StatusCode::TOO_MANY_REQUESTS), &[(RETRY_AFTER, "60")]))),
        ClaimOutcome::Linked { cookie } => return linked(&cookie),
        ClaimOutcome::Refused => "refused",
        ClaimOutcome::Expired => "expired",
        ClaimOutcome::Cancelled => "cancelled",
        ClaimOutcome::Full => "full",
    };
    sent(StatusCode::FORBIDDEN, &json!({ "reason": reason }))
}

/// A short JSON body; `Null` when it is none (not JSON, another type, declared too long).
async fn read_json(call: &mut Call) -> Result<Value, Stop> {
    let json_typed = call.header(CONTENT_TYPE).is_some_and(|kind| kind.starts_with("application/json"));
    if !json_typed || call.declared().is_some_and(|declared| declared > MAX_LINK_BODY as u64) {
        return Ok(Value::Null);
    }
    Ok(json::parse(&call.read_text(MAX_LINK_BODY).await?).unwrap_or_default())
}

/// The address an offer of each kind is answered on: a path finds no offer of the other kind.
fn offered(path: &str) -> Option<DeviceKind> {
    match path {
        "/link" => Some(DeviceKind::Mobile),
        "/link/computer" => Some(DeviceKind::Computer),
        _ => None,
    }
}

impl Server {
    pub(super) async fn link(&self, call: &mut Call) -> Handled {
        let path = call.url().path().to_owned();
        if path == "/link" && matches!(call.method(), "GET" | "HEAD") {
            let page = (!self.options.dev).then(|| resolve_inside(&self.options.dist_dir, "link.html")).flatten().filter(|page| page.is_file());
            let Some(page) = page else { return Ok(reply::empty(StatusCode::NOT_FOUND)) };
            let headers = vec![
                (REFERRER_POLICY, "no-referrer".to_owned()),
                (CACHE_CONTROL, "no-cache".to_owned()),
                (CONTENT_SECURITY_POLICY, LINK_CSP.to_owned()),
                (X_FRAME_OPTIONS, "DENY".to_owned()),
            ];
            return Ok(served::file(&page, headers).await?);
        }
        let via = via_of(self.host_kind(call));
        let (Some(devices), Some(via), "POST") = (self.options.devices.clone(), via, call.method()) else {
            return Ok(reply::empty(StatusCode::NOT_FOUND));
        };
        if !self.origin_allowed(call) {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        match path.as_str() {
            "/device/challenge" => match self.principal(call) {
                Some(Principal::Device { device_id }) => sent(StatusCode::OK, &json!({ "nonce": devices.challenge(&device_id) })),
                _ => status(StatusCode::UNAUTHORIZED),
            },
            "/device/deny" | "/device/allow" | "/device/push" => self.worker_request(call, &*devices, &path).await,
            "/link/tailscale" => {
                if !call.header("tailscale-user-login").is_some_and(|login| devices.trusted(&login)) {
                    return status(StatusCode::FORBIDDEN);
                }
                let body = read_json(call).await?;
                devices.link_trusted(&body, via).map_or_else(|| status(StatusCode::BAD_REQUEST), claimed)
            }
            _ => {
                let kind = offered(&path);
                if kind.is_none() && path != "/link/claim" {
                    return Ok(reply::empty(StatusCode::NOT_FOUND));
                }
                // no offer open: nothing to try, nothing counted
                if kind.as_ref().is_some_and(|kind| !devices.offer_open(via.clone(), kind.clone())) {
                    return status(StatusCode::NOT_FOUND);
                }
                let body = read_json(call).await?;
                let Some(kind) = kind else { return devices.claim(&body, via).map_or_else(|| status(StatusCode::BAD_REQUEST), claimed) };
                // a malformed body is a wrong try on the open offer too
                match devices.link(body, via, kind).await {
                    LinkOutcome::Requested { request_id } => sent(StatusCode::OK, &json!({ "requestId": request_id })),
                    LinkOutcome::Closed => status(StatusCode::NOT_FOUND),
                    LinkOutcome::Refused => sent(StatusCode::FORBIDDEN, &json!({ "reason": "refused" })),
                    LinkOutcome::Cancelled => sent(StatusCode::FORBIDDEN, &json!({ "reason": "cancelled" })),
                }
            }
        }
    }

    /// A linked device's service worker, which has no WebSocket: its cookie first (a stranger learns nothing more), then
    /// a nonce it was just given, signed by its key, as before a WebSocket.
    async fn worker_request(&self, call: &mut Call, devices: &dyn Devices, path: &str) -> Handled {
        let caller = self.principal(call);
        let Some(Principal::Device { device_id }) = &caller else { return status(StatusCode::UNAUTHORIZED) };
        // a phone's notifications, which a linked computer has none of
        if devices.computer(device_id) {
            return status(StatusCode::FORBIDDEN);
        }
        let body = read_json(call).await?;
        let Some(body) = body.as_object().filter(|body| devices.proof_valid(device_id, body.get("proof").and_then(Value::as_str))) else {
            return status(StatusCode::UNAUTHORIZED);
        };
        if path == "/device/push" {
            let taken = body.len() == 2 && body.get("subscription").is_some_and(|subscription| devices.resubscribe(device_id, subscription));
            return status(if taken { StatusCode::NO_CONTENT } else { StatusCode::BAD_REQUEST });
        }
        // the proof, a session and its request, nothing else: the path is the decision, never "always"
        let id = |name: &str| body.get(name).and_then(Value::as_str).filter(|value| is_id(value, 100));
        let (3, true, Some(session), Some(request)) = (body.len(), body.contains_key("proof"), id("sessionId"), id("requestId")) else {
            return status(StatusCode::BAD_REQUEST);
        };
        let address = self.policy(|policy| client_address(policy, &call.parts.headers, Some(call.ends.client.ip())));
        let decide = if path == "/device/allow" { Devices::allow } else { Devices::deny };
        status(if decide(devices, device_id, session, request, &address) { StatusCode::NO_CONTENT } else { StatusCode::CONFLICT })
    }
}
