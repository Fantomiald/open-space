//! shared/devices.ts, access.ts and push.ts: the linked phones and computers, how they reach this one, and what a
//! notification carries to them.

use std::sync::LazyLock;

use fancy_regex::Regex;
use ring::hmac;
use serde_json::Value;

use shared::accounts::js;
use shared::types::{
    AccessKnown, AccessState, AccessWait, AccessWatch, AttentionKind, DeviceKind, DevicePermission, DevicePermissions, DeviceVia, DevicesState, Num, PushDetail, PushLabels,
    PushPayload, TailscaleFacts,
};

// ── Linked devices (devices.ts) ─────────────────────────────────────────────

/// At most this many devices linked at once.
pub const MAX_DEVICES: usize = 5;
/// How long an offer (the QR code) can be scanned, and its request approved.
pub const OFFER_TTL_MS: f64 = 2.0 * 60_000.0;
/// A device not used for this long is unlinked on its own (sliding: each connection starts it again).
pub const DEVICE_IDLE_MS: f64 = 30.0 * 24.0 * 3_600_000.0;
pub const MAX_DEVICE_NAME: usize = 40;

/// How a device is linked, so how it comes in: under this computer's Tailscale name, the only access there is.
pub const DEVICE_VIAS: [DeviceVia; 1] = [DeviceVia::Tailscale];
pub const DEVICE_KINDS: [DeviceKind; 2] = [DeviceKind::Mobile, DeviceKind::Computer];

/// No device, no pairing, the access off.
pub fn no_devices() -> DevicesState {
    let access = [(DeviceVia::Tailscale.as_str().to_owned(), AccessState::Off)].into_iter().collect();
    DevicesState { devices: Vec::new(), pairing: None, max: Num(MAX_DEVICES as f64), access }
}

pub const DEVICE_PERMISSIONS: [DevicePermission; 6] =
    [DevicePermission::Notes, DevicePermission::Files, DevicePermission::Branches, DevicePermission::Triggers, DevicePermission::Preferences, DevicePermission::Full];

/// A settings file from before these permissions gets them: the notes, and nothing else.
pub const DEFAULT_DEVICE_PERMISSIONS: DevicePermissions = DevicePermissions { notes: true, files: false, branches: false, triggers: false, preferences: false, full: false };

/// The permissions found in untrusted JSON, a permission missing or not a boolean taking its default; none when it is no
/// object.
pub fn parse_device_permissions(raw: &Value) -> Option<DevicePermissions> {
    let found = raw.as_object()?;
    let of = |key, default| found.get(key).and_then(Value::as_bool).unwrap_or(default);
    let default = DEFAULT_DEVICE_PERMISSIONS;
    Some(DevicePermissions {
        notes: of("notes", default.notes),
        files: of("files", default.files),
        branches: of("branches", default.branches),
        triggers: of("triggers", default.triggers),
        preferences: of("preferences", default.preferences),
        full: of("full", default.full),
    })
}

/// Settings no device changes, a full one included: its own permissions, the lines that launch a program (the added
/// agents', the projects' scripts), the folder sessions may then work in, and the Mac's password.
pub const MASTER_ONLY_PREFERENCES: [&str; 6] = ["devicePermissions", "agents", "projectScripts", "worktreesFolder", "lidAwake", "cachesFreed"];

/// The device's name as typed: control characters out, spaces folded, bounded; none when nothing is left.
pub fn device_name(raw: &Value) -> Option<String> {
    let typed: String = raw.as_str()?.chars().filter(|char| !char.is_control()).collect();
    let words: Vec<&str> = typed.split(js::is_space).filter(|word| !word.is_empty()).collect();
    Some(js::cut(&words.join(" "), MAX_DEVICE_NAME)).filter(|name| !name.is_empty())
}

/// The first of `names` whose pattern the user agent matches.
fn named(user_agent: &str, names: &[(Regex, &'static str)]) -> Option<&'static str> {
    names.iter().find(|(pattern, _)| pattern.is_match(user_agent).unwrap_or(false)).map(|(_, name)| *name)
}

fn patterns<const N: usize>(list: [(&str, &'static str); N]) -> [(Regex, &'static str); N] {
    list.map(|(pattern, name)| (Regex::new(pattern).expect("a pattern of this file"), name))
}

/// A name to start from, "<browser> · <device>" ("Firefox · Android", "Safari · iPhone"): pairing binds one browser, and the
/// name says which. A part the user agent does not give is left out; none: `fallback`.
pub fn guessed_device_name(user_agent: &str, touch_points: u32, fallback: &str) -> String {
    // the patterns spell out JavaScript's `\b`: a word ends at anything but an ASCII letter, a digit or `_`
    static BROWSERS: LazyLock<[(Regex, &str); 6]> = LazyLock::new(|| {
        patterns([
            (r"(?<![0-9A-Za-z_])(?:Firefox|FxiOS)/", "Firefox"),
            (r"(?<![0-9A-Za-z_])(?:EdgA?|EdgiOS)/", "Edge"),
            (r"(?<![0-9A-Za-z_])OPR/", "Opera"),
            (r"(?<![0-9A-Za-z_])SamsungBrowser/", "Samsung Internet"),
            (r"(?<![0-9A-Za-z_])(?:Chrome|CriOS)/", "Chrome"),
            (r"(?<![0-9A-Za-z_])Version/[0-9.]+.*(?<![0-9A-Za-z_])Safari/", "Safari"),
        ])
    });
    static IPHONE: LazyLock<[(Regex, &str); 1]> = LazyLock::new(|| patterns([(r"(?<![0-9A-Za-z_])iPhone(?![0-9A-Za-z_])", "iPhone")]));
    static IPAD: LazyLock<[(Regex, &str); 1]> = LazyLock::new(|| patterns([(r"(?<![0-9A-Za-z_])iPad(?![0-9A-Za-z_])", "iPad")]));
    static MAC: LazyLock<[(Regex, &str); 1]> = LazyLock::new(|| patterns([(r"(?<![0-9A-Za-z_])Macintosh(?![0-9A-Za-z_])", "iPad")]));
    static ANDROID: LazyLock<[(Regex, &str); 1]> = LazyLock::new(|| patterns([(r"(?<![0-9A-Za-z_])Android(?![0-9A-Za-z_])", "Android")]));
    let device = named(user_agent, &*IPHONE)
        .or_else(|| named(user_agent, &*IPAD))
        // an iPad says it is a Mac: only its touch screen tells them apart
        .or_else(|| (touch_points > 1).then(|| named(user_agent, &*MAC)).flatten())
        .or_else(|| named(user_agent, &*ANDROID));
    let parts: Vec<&str> = [named(user_agent, &*BROWSERS), device].into_iter().flatten().collect();
    Some(js::cut(&parts.join(" · "), MAX_DEVICE_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| fallback.to_owned())
}

/// The 6 digits both screens show while a phone asks to be linked: HMAC-SHA256 keyed by the offer's code (from the QR)
/// over the phone's nonce, cut down as HOTP does (RFC 4226 §5.3, with SHA-256 as TOTP allows, RFC 6238). Someone who
/// photographed the QR and asks first sends another nonce, so the desktop shows digits that differ from the user's phone.
pub fn verification_code(code: &str, nonce: &str) -> String {
    let mac = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, code.as_bytes()), nonce.as_bytes());
    let mac = mac.as_ref();
    let offset = usize::from(mac[mac.len() - 1] & 0x0f);
    let value = u32::from_be_bytes([mac[offset], mac[offset + 1], mac[offset + 2], mac[offset + 3]]) & 0x7fff_ffff;
    format!("{:06}", value % 1_000_000)
}

/// "418207" as shown: "418 207".
pub fn spaced_code(code: &str) -> String {
    let (first, rest) = code.split_at(code.char_indices().nth(3).map_or(code.len(), |(at, _)| at));
    format!("{first} {rest}")
}

// ── Reaching this computer (access.ts) ──────────────────────────────────────

fn waiting(reason: AccessWait) -> AccessState {
    AccessState::Waiting { reason, detail: None }
}

/// Why `tailscale serve` failed, from what it said: certificates off in the tailnet (it names HTTPS, or the admin page that
/// turns serving on, or waits there until the command times out) or anything else.
pub fn serve_problem(message: &str) -> AccessWait {
    static HTTPS_OFF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"https|certificate|serve is not enabled|login\.tailscale\.com/f/|timed? ?out|killed|sigterm").expect("a pattern of this file"));
    // ASCII case only, as `/i` reads these words
    if HTTPS_OFF.is_match(&message.to_ascii_lowercase()).unwrap_or(false) { AccessWait::HttpsOff } else { AccessWait::Failed }
}

pub fn tailscale_state(facts: &TailscaleFacts) -> AccessState {
    let seen = &facts.seen;
    if !facts.enabled {
        return AccessState::Off;
    }
    // what was seen before the access was turned on says nothing yet
    if !seen.checked {
        return waiting(AccessWait::Starting);
    }
    if !seen.installed {
        return waiting(AccessWait::NoTailscale);
    }
    let Some(name) = seen.name.as_deref().filter(|name| !name.is_empty()) else {
        return waiting(AccessWait::SignedOut);
    };
    if seen.taken == Some(true) {
        return waiting(AccessWait::Taken);
    }
    // a serve for another name (Tailscale renamed the computer) says nothing of this one
    let Some(serve) = seen.serve.as_ref().filter(|serve| serve.name == name) else {
        return waiting(AccessWait::Starting);
    };
    match &serve.error {
        Some(error) => AccessState::Waiting { reason: serve_problem(error), detail: Some(error.clone()).filter(|error| !error.is_empty()) },
        None => AccessState::Ready { address: format!("https://{name}") },
    }
}

/// What the desktop's page shows of an access while the user just switched it (`wanted`, the setting as the page has it, not
/// yet applied): off at once when switched off, starting until the server says more when switched on.
pub fn access_shown(state: &AccessState, wanted: bool) -> AccessState {
    match state {
        _ if !wanted => AccessState::Off,
        AccessState::Off => waiting(AccessWait::Starting),
        state => state.clone(),
    }
}

/// Serving again an address another program took away: at most RESERVE_MAX times within RESERVE_WINDOW_MS, else the two
/// would fight for it.
pub const RESERVE_MAX: usize = 2;
pub const RESERVE_WINDOW_MS: f64 = 10.0 * 60_000.0;

/// Whether to serve again now, and the times served again that still count (to pass on the next time).
pub fn serve_again(times: &[f64], now: f64) -> (bool, Vec<f64>) {
    let mut recent: Vec<f64> = times.iter().copied().filter(|time| now - time < RESERVE_WINDOW_MS).collect();
    let serve = recent.len() < RESERVE_MAX;
    if serve {
        recent.push(now);
    }
    (serve, recent)
}

/// How long the server waits before it looks at Tailscale again: soon while a switched-on access does not work, so it comes
/// back by itself.
pub const ACCESS_RETRY_MS: f64 = 7_000.0;
pub const ACCESS_CHECK_MS: f64 = 30_000.0;
/// At the start (or once switched on), an access is given this long to get ready before the user is told it does not.
pub const ACCESS_GRACE_MS: f64 = 60_000.0;

/// What there is to tell the desktop of the access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessNews {
    Lost,
    Back,
}

/// The news of the access to tell the desktop (a notification), from what it was last told and the state just seen: it went
/// down or came back, once each. 'starting' is only on the way to another state: nothing is told of it. At the start, a state
/// that is not ready is told only once ACCESS_GRACE_MS have gone by (Tailscale launched after Snowkite in the morning);
/// switched off, nothing is told and the watch starts again.
pub fn access_news(watch: &AccessWatch, state: &AccessState, now: f64) -> (AccessWatch, Option<AccessNews>) {
    let known = |known| AccessWatch { known, since: watch.since };
    let down = watch.known == Some(AccessKnown::Down);
    match state {
        AccessState::Off => (AccessWatch { known: None, since: Num(now) }, None),
        AccessState::Ready { .. } => (known(Some(AccessKnown::Ready)), down.then_some(AccessNews::Back)),
        AccessState::Waiting { reason, .. } if *reason == AccessWait::Starting || down => (watch.clone(), None),
        AccessState::Waiting { .. } if watch.known.is_none() && now - watch.since.0 < ACCESS_GRACE_MS => (watch.clone(), None),
        AccessState::Waiting { .. } => (known(Some(AccessKnown::Down)), Some(AccessNews::Lost)),
    }
}

// ── Notifications (push.ts) ─────────────────────────────────────────────────

/// How much a notification says on a locked screen (Preferences.pushDetail).
pub const PUSH_DETAILS: [PushDetail; 3] = [PushDetail::Discreet, PushDetail::Name, PushDetail::Full];

/// A settings file from before Web Push has none: the session's name, nothing of what it does.
pub const DEFAULT_PUSH_DETAIL: PushDetail = PushDetail::Name;

pub fn is_push_detail(value: &str) -> bool {
    !matches!(PushDetail::from(value), PushDetail::Other(_))
}

/// A session's or a permission request's id, as the worker and the server's endpoints read it: `^[\w-]{1,100}$`.
pub fn is_push_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The payload as it is read (it came from our server, encrypted, but is read like any input); none when it is not one.
pub fn parse_push_payload(raw: &Value) -> Option<PushPayload> {
    let text = |value: &Value, key: &str, max: usize| value.get(key)?.as_str().filter(|text| js::len(text) <= max).map(str::to_owned);
    let id = |key: &str| raw.get(key)?.as_str().filter(|id| is_push_id(id)).map(str::to_owned);
    let kind = AttentionKind::from(raw.get("kind")?.as_str()?);
    if matches!(kind, AttentionKind::Other(_)) {
        return None;
    }
    let request_id = match raw.get("requestId") {
        Some(_) => Some(id("requestId")?),
        None => None,
    };
    let labels = raw.get("labels")?;
    Some(PushPayload {
        title: text(raw, "title", 200)?,
        body: text(raw, "body", 400)?,
        session_id: id("sessionId")?,
        kind,
        request_id,
        labels: PushLabels { allow: text(labels, "allow", 40)?, deny: text(labels, "deny", 40)?, denied: text(labels, "denied", 200)? },
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use shared::types::{AccessKnown, AccessState, AccessWait, AccessWatch, Num, ServeOutcome, TailscaleFacts, TailscaleSeen};

    /// cuts the HMAC-SHA256 down to 6 digits as TOTP does (RFC 6238 test vector, T = 1)
    #[test]
    fn cuts_the_hmac_down_to_6_digits() {
        // RFC 6238 appendix B, SHA-256 seed, time 59 s: 46119246 on 8 digits, so 119246 on 6
        assert_eq!(verification_code("12345678901234567890123456789012", "\0\0\0\0\0\0\0\u{1}"), "119246");
        assert_eq!(spaced_code("418207"), "418 207");
    }

    /// names a device after the browser and the device it runs on, whichever other browsers its user agent claims to be
    #[test]
    fn names_a_device_after_its_browser() {
        let chrome_like = "AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36";
        let apple = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X)";
        let cases = [
            ("Mozilla/5.0 (Android 14; Mobile; rv:130.0) Gecko/130.0 Firefox/130.0".to_owned(), 5, "Firefox · Android"),
            (format!("Mozilla/5.0 (Linux; Android 14; Pixel 8) {chrome_like}"), 5, "Chrome · Android"),
            (format!("Mozilla/5.0 (Linux; Android 14; Pixel 8) {chrome_like} EdgA/130.0.0.0"), 5, "Edge · Android"),
            (format!("{iphone} {apple} Version/17.5 Mobile/15E148 Safari/604.1"), 5, "Safari · iPhone"),
            (format!("{iphone} {apple} CriOS/130.0 Mobile/15E148 Safari/604.1"), 5, "Chrome · iPhone"),
            (format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {apple} Version/17.5 Safari/605.1.15"), 5, "Safari · iPad"),
            ("Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0".to_owned(), 0, "Firefox"),
            ("curl/8.0".to_owned(), 0, "Téléphone"),
        ];
        for (agent, touch, expected) in cases {
            assert_eq!(guessed_device_name(&agent, touch, "Téléphone"), expected, "{agent}");
        }
    }

    #[test]
    fn ends_a_word_where_javascript_does() {
        // a letter that is not ASCII ends a word for `\b`
        assert_eq!(guessed_device_name("iPad漢", 0, "Phone"), "iPad");
        assert_eq!(guessed_device_name("éChrome/1 漢Android漢", 0, "Phone"), "Chrome · Android");
        // and is no capital of an ASCII one for `/i`: a long s is not an s
        assert_eq!(serve_problem("http\u{17f}"), AccessWait::Failed);
        assert_eq!(serve_problem("HTTPS is off"), AccessWait::HttpsOff);
    }

    #[test]
    fn cleans_a_typed_device_name() {
        assert_eq!(device_name(&json!("  My\u{0} \u{a0} phone\u{9f} ")), Some("My phone".to_owned()));
        assert_eq!(device_name(&json!("x".repeat(50))).map(|name| name.len()), Some(40));
        for refused in [json!(" \n "), json!(7), json!(null)] {
            assert_eq!(device_name(&refused), None, "{refused}");
        }
    }

    #[test]
    fn gives_a_missing_permission_its_default() {
        let read = parse_device_permissions(&json!({ "files": true, "notes": "no" })).map(|permissions| serde_json::to_value(permissions).unwrap());
        assert_eq!(read, Some(json!({ "notes": true, "files": true, "branches": false, "triggers": false, "preferences": false, "full": false })));
        for refused in [json!(null), json!([]), json!("full")] {
            assert_eq!(parse_device_permissions(&refused), None, "{refused}");
        }
    }

    #[test]
    fn starts_with_no_device_and_the_access_off() {
        assert_eq!(serde_json::to_value(no_devices()).unwrap(), json!({ "devices": [], "pairing": null, "max": 5, "access": { "tailscale": { "state": "off" } } }));
    }

    const NAME: &str = "studio.tail0000aa.ts.net";

    fn served(name: &str, error: Option<&str>) -> Option<ServeOutcome> {
        Some(ServeOutcome { name: name.to_owned(), ok: error.is_none(), error: error.map(str::to_owned) })
    }

    fn seen() -> TailscaleFacts {
        let seen = TailscaleSeen { checked: true, installed: true, name: Some(NAME.to_owned()), serve: served(NAME, None), taken: None };
        TailscaleFacts { seen, enabled: true }
    }

    fn with(change: impl FnOnce(&mut TailscaleFacts)) -> AccessState {
        let mut facts = seen();
        change(&mut facts);
        tailscale_state(&facts)
    }

    fn ready() -> AccessState {
        AccessState::Ready { address: format!("https://{NAME}") }
    }

    fn waiting(reason: AccessWait) -> AccessState {
        AccessState::Waiting { reason, detail: None }
    }

    /// is ready with its address once Tailscale serves this computer’s name
    #[test]
    fn is_ready_with_its_address() {
        assert_eq!(tailscale_state(&seen()), ready());
    }

    /// is off when switched off, whatever Tailscale does
    #[test]
    fn is_off_when_switched_off() {
        assert_eq!(with(|facts| facts.enabled = false), AccessState::Off);
    }

    /// waits, with the step that is missing, whenever something is
    #[test]
    fn waits_with_the_missing_step() {
        let refused = |error: &str| with(|facts| facts.seen.serve = served(NAME, Some(error)));
        let states = [
            with(|facts| facts.seen.checked = false),
            with(|facts| facts.seen.installed = false),
            with(|facts| facts.seen.name = None),
            with(|facts| facts.seen.serve = None),
            // served under the name it had before (renamed since)
            with(|facts| facts.seen.serve = served("old.tail0000aa.ts.net", None)),
            refused("Serve is not enabled on your tailnet. To enable, visit: https://login.tailscale.com/f/serve?node=x"),
            refused("Command failed: tailscale serve (killed by SIGTERM)"),
            refused("permission denied"),
        ];
        let reasons = states.map(|state| match state {
            AccessState::Waiting { reason, .. } => reason.as_str().to_owned(),
            other => format!("{other:?}"),
        });
        assert_eq!(reasons, ["starting", "noTailscale", "signedOut", "starting", "starting", "httpsOff", "httpsOff", "failed"]);
    }

    /// says what went wrong when it is nothing it knows
    #[test]
    fn says_what_went_wrong() {
        let state = with(|facts| facts.seen.serve = served(NAME, Some("permission denied")));
        assert_eq!(state, AccessState::Waiting { reason: AccessWait::Failed, detail: Some("permission denied".to_owned()) });
    }

    const START: f64 = 1_000_000.0;

    /// The news told along a run of states seen, each `step` ms after the last, from the start.
    fn told(states: &[AccessState], step: f64) -> Vec<Option<AccessNews>> {
        let mut watch = AccessWatch { known: None, since: Num(START) };
        let mut news = Vec::new();
        for (index, state) in states.iter().enumerate() {
            let next = access_news(&watch, state, START + (index as f64 + 1.0) * step);
            watch = next.0;
            news.push(next.1);
        }
        news
    }

    fn stopped() -> AccessState {
        waiting(AccessWait::SignedOut)
    }

    /// tells once that it went down, once that it came back, nothing on the polls between
    #[test]
    fn tells_once_down_and_once_back() {
        let states = [ready(), stopped(), stopped(), stopped(), ready(), ready()];
        assert_eq!(told(&states, 7000.0), [None, Some(AccessNews::Lost), None, None, Some(AccessNews::Back), None]);
    }

    /// tells nothing at the start while it is only starting, nor once it gets ready
    #[test]
    fn tells_nothing_while_starting() {
        assert_eq!(told(&[waiting(AccessWait::Starting), waiting(AccessWait::Starting), ready()], 7000.0), [None, None, None]);
    }

    /// at the start, tells that it does not work only once a minute went by (Tailscale launched later in the morning)
    #[test]
    fn gives_a_minute_at_the_start() {
        assert_eq!(told(&[stopped(), stopped(), stopped()], 25_000.0), [None, None, Some(AccessNews::Lost)]);
        assert_eq!(told(&[stopped(), ready()], 25_000.0), [None, None]);
    }

    /// tells nothing of the access switched off, and gives it a minute again once switched back on
    #[test]
    fn tells_nothing_switched_off() {
        assert_eq!(told(&[ready(), AccessState::Off, stopped(), ready()], 7000.0), [None, None, None, None]);
        let watch = AccessWatch { known: Some(AccessKnown::Down), since: Num(START) };
        assert_eq!(access_news(&watch, &AccessState::Off, 5.0).0, AccessWatch { known: None, since: Num(5.0) });
    }

    /// serves again twice within ten minutes, then stops so the two programs do not fight
    #[test]
    fn serves_again_twice() {
        let mut times = Vec::new();
        let answers = [0.0, 30_000.0, 60_000.0, 90_000.0].map(|now| {
            let (serve, next) = serve_again(&times, now);
            times = next;
            serve
        });
        assert_eq!(answers, [true, true, false, false]);
        assert_eq!(RESERVE_MAX, 2);
    }

    /// counts only what is within the window: it serves again once the old ones are older than ten minutes
    #[test]
    fn counts_only_within_the_window() {
        assert!(serve_again(&[0.0, 30_000.0], RESERVE_WINDOW_MS).0);
        assert!(!serve_again(&[0.0, 30_000.0], RESERVE_WINDOW_MS - 1.0).0);
    }

    /// is waiting, with its own reason, while taken
    #[test]
    fn is_waiting_while_taken() {
        assert_eq!(with(|facts| facts.seen.taken = Some(true)), waiting(AccessWait::Taken));
    }

    #[test]
    fn shows_what_the_user_just_switched() {
        assert_eq!(access_shown(&ready(), false), AccessState::Off);
        assert_eq!(access_shown(&AccessState::Off, true), waiting(AccessWait::Starting));
        assert_eq!(access_shown(&ready(), true), ready());
    }

    fn payload() -> Value {
        json!({ "title": "t", "body": "b", "sessionId": "s-1", "kind": "permission", "requestId": "r_1",
            "labels": { "allow": "Allow", "deny": "Deny", "denied": "Denied" } })
    }

    #[test]
    fn reads_a_notification_and_refuses_what_is_not_one() {
        let read = parse_push_payload(&payload()).expect("a payload");
        assert_eq!(serde_json::to_value(&read).unwrap(), payload());
        let broken = [("title", json!("x".repeat(201))), ("sessionId", json!("a b")), ("kind", json!("other")), ("requestId", json!(null)), ("labels", json!({}))];
        for (field, value) in broken {
            let mut raw = payload();
            raw[field] = value;
            assert_eq!(parse_push_payload(&raw), None, "{field}");
        }
        assert!(is_push_detail("full") && !is_push_detail("all"));
        assert_eq!(PUSH_DETAILS.map(|detail| detail.as_str().to_owned()), ["discreet", "name", "full"]);
    }
}
