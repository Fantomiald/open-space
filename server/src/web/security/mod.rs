//! Who may call: secret, cookies, origins.
//!
//! Access control for the local server: Host and Origin allow-lists, a request-target parser that never panics, and the
//! cookies. The master cookie's value is a secret kept in OFFICE_DIR (0600) so that it survives restarts: a browser is
//! authorised once through the /pair link, then http://127.0.0.1:<port> keeps working. It is only good under this
//! computer's own names (127.0.0.1, localhost). A phone, once the user turns its access on, comes through
//! `tailscale serve` under https://<this computer>.ts.net, where only a device cookie is good (a token of its own),
//! never the master one. Only [`read_or_create_secret`] touches the disk.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use hyper::HeaderMap;
use hyper::header::{COOKIE, HOST, HeaderValue, ORIGIN};
use ring::hmac::{self, HMAC_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use shared::types::{DeviceVia, Secret};
use url::Url;

use crate::base::stored_file::write_whole;
use crate::base::text;

/// The value of the `Host` and `Origin` headers this server answers to, and its secret.
#[derive(Debug, Clone)]
pub struct AccessPolicy {
    /// exact `Host` header values accepted, e.g. "127.0.0.1:4848"; the phone's Tailscale name joins them while its access is on
    pub allowed_hosts: HashSet<String>,
    /// exact `Origin` header values accepted for WebSocket upgrades
    pub allowed_origins: HashSet<String>,
    /// of `allowed_hosts`, the phone's Tailscale name: there, the master cookie is not good, only a device's
    pub phone_hosts: HashSet<String>,
    pub secret: Secret,
}

/// Why a WebSocket upgrade is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    BadHost,
    BadOrigin,
    BadCookie,
}

/// Who a request comes from: a browser of this computer holding the master cookie, or a linked device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    Master,
    Device { device_id: String },
}

/// Which of our names a request came under: this computer's own, or the phone's Tailscale name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    Local,
    Phone,
}

/// The device a device cookie's value is good for, when it was linked the way the request came; else None.
pub type DeviceOf<'a> = dyn Fn(&str, DeviceVia) -> Option<String> + 'a;

pub const SESSION_COOKIE: &str = "poste_session";
/// A device's own cookie ("<id>.<token>"), under another name than the master one.
pub const DEVICE_COOKIE: &str = "os_device";
/// 400 days, the longest lifetime browsers accept.
const COOKIE_MAX_AGE_S: u32 = 400 * 24 * 3600;
/// Takes back the master cookie a phone was given by the old /pair link: it is no longer good there.
pub const CLEARED_SESSION_COOKIE: &str = "poste_session=; Path=/; Max-Age=0; HttpOnly; SameSite=Strict";

/// 32 random bytes, in base64url.
pub fn create_secret() -> Secret {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    Secret::from(BASE64URL.encode(bytes))
}

/// The secret stored in `file`, created (0600, in a 0700 folder) on first use or when the file is unreadable.
pub fn read_or_create_secret(file: &Path) -> io::Result<Secret> {
    if let Ok(stored) = fs::read_to_string(file) {
        let stored = text::trim(&stored);
        if stored.len() >= 43 && stored.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
            return Ok(Secret::from(stored.to_owned()));
        }
    }
    let secret = create_secret();
    write_whole(file, &format!("{}\n", secret.expose()))?;
    Ok(secret)
}

/// Builds the allow-lists for the loopback addresses of the given ports.
pub fn loopback_policy(ports: &[u16], secret: Secret) -> AccessPolicy {
    let addresses: Vec<String> = ports.iter().flat_map(|port| ["localhost", "127.0.0.1"].map(|name| format!("{name}:{port}"))).collect();
    AccessPolicy {
        allowed_origins: addresses.iter().map(|address| format!("http://{address}")).collect(),
        allowed_hosts: addresses.into_iter().collect(),
        phone_hosts: HashSet::new(),
        secret,
    }
}

/// Lets the phone's browser in under this computer's Tailscale name (https://<name>, through `tailscale serve`).
pub fn allow_phone(policy: &mut AccessPolicy, name: &str) {
    for host in [name.to_owned(), format!("{name}:443")] {
        policy.allowed_hosts.insert(host.clone());
        policy.phone_hosts.insert(host);
    }
    policy.allowed_origins.insert(format!("https://{name}"));
}

pub fn forget_phone(policy: &mut AccessPolicy, name: &str) {
    for host in [name.to_owned(), format!("{name}:443")] {
        policy.allowed_hosts.remove(&host);
        policy.phone_hosts.remove(&host);
    }
    policy.allowed_origins.remove(&format!("https://{name}"));
}

/// The phone's name when `host` is its mods address (<name>:8443, see [`allow_phone`]), else None.
pub fn phone_mods_host<'a>(policy: &AccessPolicy, host: &'a str, mods_port: u16) -> Option<&'a str> {
    let name = host.strip_suffix(&format!(":{mods_port}"))?;
    policy.allowed_origins.contains(&format!("https://{name}")).then_some(name)
}

/// Constant-time comparison: ring compares the two HMACs without stopping at the first difference.
pub fn secrets_match(expected: &str, provided: Option<&str>) -> bool {
    let Some(provided) = provided.filter(|provided| !provided.is_empty()) else { return false };
    let key = hmac::Key::new(HMAC_SHA256, expected.as_bytes());
    hmac::verify(&key, provided.as_bytes(), hmac::sign(&key, expected.as_bytes()).as_ref()).is_ok()
}

/// A header's text as node reads it: one character for each byte.
fn latin1(value: &HeaderValue) -> String {
    value.as_bytes().iter().map(|&byte| char::from(byte)).collect()
}

/// Every value of a header sent more than once, joined as node joins them.
fn joined(headers: &HeaderMap, name: hyper::header::HeaderName, separator: &str) -> Option<String> {
    let values: Vec<String> = headers.get_all(name).iter().map(latin1).collect();
    (!values.is_empty()).then(|| values.join(separator))
}

/// The `Cookie` header of a request.
pub fn cookie_header(headers: &HeaderMap) -> Option<String> {
    joined(headers, COOKIE, "; ")
}

/// The value of one cookie in a `Cookie` header, or None.
pub fn read_cookie<'a>(header: Option<&'a str>, name: &str) -> Option<&'a str> {
    header?.split(';').find_map(|part| {
        let (key, value) = part.split_once('=')?;
        (text::trim(key) == name).then(|| text::trim(value))
    })
}

/// HttpOnly: page scripts never see it. SameSite=Strict: no other site can make the browser send it.
pub fn session_cookie(secret: &Secret) -> Secret {
    Secret::from(format!("{SESSION_COOKIE}={}; Path=/; Max-Age={COOKIE_MAX_AGE_S}; HttpOnly; SameSite=Strict", secret.expose()))
}

/// Secure as well: it is only ever set under the phone's https addresses.
pub fn device_cookie(value: &str) -> Secret {
    Secret::from(format!("{DEVICE_COOKIE}={value}; Path=/; Max-Age={COOKIE_MAX_AGE_S}; HttpOnly; Secure; SameSite=Strict"))
}

pub fn has_session_cookie(policy: &AccessPolicy, headers: &HeaderMap) -> bool {
    secrets_match(policy.secret.expose(), read_cookie(cookie_header(headers).as_deref(), SESSION_COOKIE))
}

/// The `Host` header when it is one of ours, in lower case. Of several, node keeps the first.
fn our_host(policy: &AccessPolicy, headers: &HeaderMap) -> Option<String> {
    let host = latin1(headers.get(HOST)?).to_ascii_lowercase();
    policy.allowed_hosts.contains(&host).then_some(host)
}

/// DNS-rebinding guard: the Host header must be one of our own names.
pub fn host_allowed(policy: &AccessPolicy, headers: &HeaderMap) -> bool {
    our_host(policy, headers).is_some()
}

/// Which of our names a request came under; None for any other.
pub fn host_kind(policy: &AccessPolicy, headers: &HeaderMap) -> Option<HostKind> {
    our_host(policy, headers).map(|host| if policy.phone_hosts.contains(&host) { HostKind::Phone } else { HostKind::Local })
}

/// The way a device comes in under that kind of name; None under this computer's own.
pub fn via_of(kind: Option<HostKind>) -> Option<DeviceVia> {
    (kind == Some(HostKind::Phone)).then_some(DeviceVia::Tailscale)
}

/// Who a request comes from: the master cookie under this computer's own names only, a device's cookie under the phone's
/// names only (`device_of`: the device a cookie value is good for, if it was linked that way). None: nobody we know.
pub fn principal_of(policy: &AccessPolicy, headers: &HeaderMap, device_of: &DeviceOf) -> Option<Principal> {
    let kind = host_kind(policy, headers);
    if kind == Some(HostKind::Local) {
        return has_session_cookie(policy, headers).then_some(Principal::Master);
    }
    let via = via_of(kind)?;
    let cookies = cookie_header(headers);
    let value = read_cookie(cookies.as_deref(), DEVICE_COOKIE).filter(|value| !value.is_empty())?;
    device_of(value, via).map(|device_id| Principal::Device { device_id })
}

/// Parses a request target ("/path?query"). None for anything that is not a plain origin-form target: "//host/x" and
/// "/\host" would otherwise be read as a different authority.
pub fn parse_request_url(target: Option<&str>) -> Option<Url> {
    let target = target?;
    let rest = target.strip_prefix('/')?;
    if rest.starts_with(['/', '\\']) || rest.contains(['\t', '\n', '\r']) {
        return None;
    }
    Url::parse("http://localhost").ok()?.join(target).ok()
}

/// Where a request comes from, for Settings > Devices: under the phone's name it reaches us from `tailscale serve` on
/// this computer, which names the device's Tailscale address in X-Forwarded-For; otherwise the socket's own (`remote`).
pub fn client_address(policy: &AccessPolicy, headers: &HeaderMap, remote: Option<IpAddr>) -> String {
    let forwarded = (host_kind(policy, headers) == Some(HostKind::Phone))
        .then(|| headers.get("x-forwarded-for"))
        .flatten()
        .map(latin1)
        .and_then(|all| all.split(',').next().map(|first| text::trim(first).to_owned()))
        .filter(|first| (2..=45).contains(&first.len()) && first.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b':' || byte == b'.'));
    forwarded.or_else(|| remote.map(|address| address.to_string())).unwrap_or_default()
}

/// Whether a request comes from Snowkite's own page (its Origin), as the WebSocket and the uploads must.
pub fn origin_allowed(policy: &AccessPolicy, headers: &HeaderMap) -> bool {
    joined(headers, ORIGIN, ", ").is_some_and(|origin| policy.allowed_origins.contains(&origin))
}

/// Everything a WebSocket upgrade must satisfy, in this order: Host, Origin and a cookie good under that Host
/// ([`principal_of`]). A device's also needs its proof, checked by the caller.
pub fn check_upgrade(policy: &AccessPolicy, headers: &HeaderMap, device_of: &DeviceOf) -> Result<Principal, Refusal> {
    if !host_allowed(policy, headers) {
        return Err(Refusal::BadHost);
    }
    if !origin_allowed(policy, headers) {
        return Err(Refusal::BadOrigin);
    }
    principal_of(policy, headers, device_of).ok_or(Refusal::BadCookie)
}

/// A key of one thing (a session, a bot, a mod), derived from the secret: nothing to store, and it gives nothing else away.
fn derive(secret: &Secret, purpose: &str, id: &str) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(HMAC_SHA256, secret.expose().as_bytes()), format!("{purpose}:{id}").as_bytes())
}

/// The first 32 hex digits, for the keys that go in an address.
fn short_key(secret: &Secret, purpose: &str, id: &str) -> Secret {
    Secret::from(derive(secret, purpose, id).as_ref()[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// All of it, in base64url.
fn long_key(secret: &Secret, purpose: &str, id: &str) -> Secret {
    Secret::from(BASE64URL.encode(derive(secret, purpose, id)))
}

pub fn browser_key(secret: &Secret, session_id: &str) -> Secret {
    short_key(secret, "browser", session_id)
}

pub fn computer_key(secret: &Secret, session_id: &str) -> Secret {
    long_key(secret, "computer", session_id)
}

pub fn session_mcp_key(secret: &Secret, session_id: &str) -> Secret {
    long_key(secret, "mcp", session_id)
}

/// What a session's agent reaches one connected tool by (/relay/<session>/<connection>/<key>).
pub fn relay_key(secret: &Secret, session_id: &str, connection: &str) -> Secret {
    long_key(secret, "tool", &format!("{session_id}:{connection}"))
}

pub fn messenger_mcp_key(secret: &Secret, bot_id: &str) -> Secret {
    long_key(secret, "mcp-messenger", bot_id)
}

pub fn mod_key(secret: &Secret, id: &str) -> Secret {
    short_key(secret, "mod", id)
}

pub fn secrets_key(secret: &Secret, session_id: &str) -> Secret {
    short_key(secret, "secrets", session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::header::{COOKIE, HOST, HeaderName, HeaderValue, ORIGIN};
    use std::fs;

    const NAME: &str = "mac.tail875b6e.ts.net";

    fn headers(pairs: &[(HeaderName, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(name.clone(), HeaderValue::from_bytes(value.as_bytes()).unwrap());
        }
        map
    }

    fn policy() -> AccessPolicy {
        loopback_policy(&[4848], Secret::from("secret-value".to_owned()))
    }

    fn nobody(_: &str, _: DeviceVia) -> Option<String> {
        None
    }

    fn dev1(value: &str, _: DeviceVia) -> Option<String> {
        (value == "dev1.token").then(|| "dev1".to_owned())
    }

    const GOOD_HOST: &str = "127.0.0.1:4848";
    const GOOD_ORIGIN: &str = "http://127.0.0.1:4848";
    const GOOD_COOKIE: &str = "other=1; poste_session=secret-value";

    fn upgrade(on: &AccessPolicy, host: &str, origin: Option<&str>, cookie: Option<&str>, device_of: &DeviceOf) -> Option<Refusal> {
        let mut pairs = vec![(HOST, host)];
        pairs.extend(origin.map(|origin| (ORIGIN, origin)));
        pairs.extend(cookie.map(|cookie| (COOKIE, cookie)));
        check_upgrade(on, &headers(&pairs), device_of).err()
    }

    /// parses a normal target
    #[test]
    fn parses_a_normal_target() {
        let url = parse_request_url(Some("/pair?secret=abc")).unwrap();
        assert_eq!(url.path(), "/pair");
        assert_eq!(url.query_pairs().find(|(key, _)| key == "secret").unwrap().1, "abc");
    }

    /// rejects ${JSON.stringify(target)} without throwing
    #[test]
    fn rejects_what_is_no_plain_target() {
        for target in [Some("//"), Some("/\\"), Some("//evil.example/ws"), Some("/\\evil.example"), None, Some(""), Some("http://evil.example/"), Some("relative")] {
            assert_eq!(parse_request_url(target), None, "{target:?}");
        }
    }

    /// the address rules drop tabs and line breaks, so "/<tab>/host" would be read as the authority "//host".
    #[test]
    fn rejects_an_authority_hidden_by_what_the_address_rules_drop() {
        for target in ["/\t/evil.example/ws", "/\r\\evil.example", "/\n/{", "/ws\n"] {
            assert_eq!(parse_request_url(Some(target)), None, "{target:?}");
        }
    }

    /// normalises dot segments instead of passing them through
    #[test]
    fn normalises_dot_segments() {
        assert_eq!(parse_request_url(Some("/a/../../etc/passwd")).unwrap().path(), "/etc/passwd");
    }

    /// creates distinct, long secrets
    #[test]
    fn creates_distinct_long_secrets() {
        let (a, b) = (create_secret(), create_secret());
        assert_ne!(a.expose(), b.expose());
        assert_eq!(a.expose().len(), 43);
        assert!(a.expose().chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    /// matches only the exact secret
    #[test]
    fn matches_only_the_exact_secret() {
        assert!(secrets_match("secret-value", Some("secret-value")));
        assert!(!secrets_match("secret-value", Some("secret-value ")));
        assert!(!secrets_match("secret-value", Some("")));
        assert!(!secrets_match("secret-value", None));
        // an empty secret matches nothing, not even the empty text
        assert!(!secrets_match("", Some("")));
    }

    /// keeps the secret across restarts in a 0600 file, and replaces an unreadable one
    #[test]
    fn keeps_the_secret_across_restarts() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("data").join("secret");
        let first = read_or_create_secret(&file).unwrap();
        assert_eq!(read_or_create_secret(&file).unwrap(), first);
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("{}\n", first.expose()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&file), mode(file.parent().unwrap())), (0o600, 0o700));
        }
        fs::write(&file, "short").unwrap();
        let replaced = read_or_create_secret(&file).unwrap();
        assert_ne!(replaced.expose(), "short");
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), replaced.expose());
    }

    #[test]
    fn takes_a_stored_secret_as_the_old_server_wrote_or_would_read_it() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("secret");
        let long = "a".repeat(50);
        for (stored, kept) in [
            (format!("\u{feff}  {long}\r\n").into_bytes(), true),
            (format!("{}\n", "a".repeat(42)).into_bytes(), false),
            (format!("{long}=\n").into_bytes(), false),
            (format!("{long}\nmore\n").into_bytes(), false),
            ([long.as_bytes(), b"\xff"].concat(), false),
        ] {
            fs::write(&file, &stored).unwrap();
            let read = read_or_create_secret(&file).unwrap();
            assert_eq!(read.expose() == long, kept, "{stored:?}");
        }
    }

    #[test]
    fn says_when_the_secret_cannot_be_written() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("secret");
        fs::create_dir(&file).unwrap();
        fs::write(file.join("kept"), "").unwrap();
        assert!(read_or_create_secret(&file).is_err());
    }

    /// reads one cookie out of a Cookie header
    #[test]
    fn reads_one_cookie() {
        assert_eq!(read_cookie(Some("a=1; poste_session=xyz; b=2"), "poste_session"), Some("xyz"));
        assert_eq!(read_cookie(Some("xposte_session=xyz"), "poste_session"), None);
        assert_eq!(read_cookie(None, "poste_session"), None);
    }

    /// sets an HttpOnly, SameSite=Strict cookie
    #[test]
    fn sets_a_strict_cookie() {
        assert_eq!(session_cookie(&Secret::from("s".to_owned())).expose(), "poste_session=s; Path=/; Max-Age=34560000; HttpOnly; SameSite=Strict");
        assert_eq!(device_cookie("dev1.token").expose(), "os_device=dev1.token; Path=/; Max-Age=34560000; HttpOnly; Secure; SameSite=Strict");
    }

    /// accepts loopback hosts on the configured port only
    #[test]
    fn accepts_loopback_hosts_only() {
        let policy = policy();
        let allowed = |host: &str| host_allowed(&policy, &headers(&[(HOST, host)]));
        assert!(allowed("localhost:4848"));
        assert!(allowed("127.0.0.1:4848"));
        assert!(allowed("LOCALHOST:4848"));
        assert!(!allowed("localhost:9999"));
        assert!(!allowed("rebind.attacker.example:4848"));
        assert!(!host_allowed(&policy, &HeaderMap::new()));
    }

    /// upgrades only with host, origin and session cookie all valid
    #[test]
    fn upgrades_only_with_all_three() {
        let policy = policy();
        let with = |host, origin, cookie| upgrade(&policy, host, origin, cookie, &nobody);
        assert_eq!(with(GOOD_HOST, Some(GOOD_ORIGIN), Some(GOOD_COOKIE)), None);
        assert_eq!(with("evil.example", Some(GOOD_ORIGIN), Some(GOOD_COOKIE)), Some(Refusal::BadHost));
        assert_eq!(with(GOOD_HOST, Some("http://evil.example"), Some(GOOD_COOKIE)), Some(Refusal::BadOrigin));
        assert_eq!(with(GOOD_HOST, None, Some(GOOD_COOKIE)), Some(Refusal::BadOrigin));
        assert_eq!(with(GOOD_HOST, Some("null"), Some(GOOD_COOKIE)), Some(Refusal::BadOrigin));
        assert_eq!(with(GOOD_HOST, Some(GOOD_ORIGIN), Some("poste_session=wrong")), Some(Refusal::BadCookie));
        assert_eq!(with(GOOD_HOST, Some(GOOD_ORIGIN), None), Some(Refusal::BadCookie));
    }

    /// accepts the phone through its Tailscale name only while allowed, with a device cookie
    #[test]
    fn accepts_the_phone_only_while_allowed() {
        let mut phone = policy();
        let origin = format!("https://{NAME}");
        let with = |phone: &AccessPolicy, host: &str, origin: &str, cookie: &str| upgrade(phone, host, Some(origin), Some(cookie), &dev1);
        assert_eq!(with(&phone, NAME, &origin, "os_device=dev1.token"), Some(Refusal::BadHost));
        allow_phone(&mut phone, NAME);
        assert_eq!(with(&phone, NAME, &origin, "os_device=dev1.token"), None);
        assert_eq!(with(&phone, &format!("{NAME}:443"), &origin, "os_device=dev1.token"), None);
        assert_eq!(with(&phone, NAME, &format!("http://{NAME}"), "os_device=dev1.token"), Some(Refusal::BadOrigin));
        assert_eq!(with(&phone, NAME, &origin, ""), Some(Refusal::BadCookie));
        assert_eq!(phone_mods_host(&phone, &format!("{NAME}:8443"), 8443), Some(NAME));
        assert_eq!(phone_mods_host(&phone, "evil.ts.net:8443", 8443), None);
        assert_eq!(phone_mods_host(&phone, NAME, 8443), None);
        forget_phone(&mut phone, NAME);
        assert_eq!(phone_mods_host(&phone, &format!("{NAME}:8443"), 8443), None);
        assert_eq!(with(&phone, NAME, &origin, "os_device=dev1.token"), Some(Refusal::BadHost));
        assert!(host_allowed(&phone, &headers(&[(HOST, GOOD_HOST)])));
    }

    /// takes the master cookie on this computer only, and a device cookie under the phone name only
    #[test]
    fn takes_each_cookie_under_its_own_name() {
        let mut phone = policy();
        allow_phone(&mut phone, NAME);
        let (master, device) = ("poste_session=secret-value", "os_device=dev1.token");
        let both = format!("{master}; {device}");
        let paired = Principal::Device { device_id: "dev1".to_owned() };
        for (host, cookie, expected) in [
            ("127.0.0.1:4848", master, Some(Principal::Master)),
            ("localhost:4848", device, None),
            (NAME, master, None),
            (NAME, device, Some(paired.clone())),
            (NAME, "os_device=dev1.other", None),
            (NAME, both.as_str(), Some(paired.clone())),
            ("evil.example:4848", master, None),
        ] {
            assert_eq!(principal_of(&phone, &headers(&[(HOST, host), (COOKIE, cookie)]), &dev1), expected, "{host} {cookie}");
        }
    }

    #[test]
    fn asks_for_the_device_of_the_way_the_request_came() {
        let mut phone = policy();
        allow_phone(&mut phone, NAME);
        let asked = std::cell::RefCell::new(Vec::new());
        let device_of = |value: &str, via: DeviceVia| {
            asked.borrow_mut().push((value.to_owned(), via));
            None
        };
        principal_of(&phone, &headers(&[(HOST, NAME), (COOKIE, "os_device=")]), &device_of);
        principal_of(&phone, &headers(&[(HOST, NAME), (COOKIE, "os_device=a.b")]), &device_of);
        assert_eq!(*asked.borrow(), [("a.b".to_owned(), DeviceVia::Tailscale)]);
        assert_eq!((via_of(Some(HostKind::Phone)), via_of(Some(HostKind::Local)), via_of(None)), (Some(DeviceVia::Tailscale), None, None));
        assert_eq!(host_kind(&phone, &headers(&[(HOST, NAME)])), Some(HostKind::Phone));
        assert_eq!(host_kind(&phone, &headers(&[(HOST, GOOD_HOST)])), Some(HostKind::Local));
    }

    /// node reads a header as latin-1 and joins the ones sent twice: a cookie another local server set must not lock the
    /// user out, and a second Origin must not pass.
    #[test]
    fn reads_headers_as_node_does() {
        let policy = policy();
        let mut foreign = headers(&[(HOST, GOOD_HOST), (ORIGIN, GOOD_ORIGIN)]);
        foreign.append(COOKIE, HeaderValue::from_bytes(b"name=Jos\xc3\xa9\xa0").unwrap());
        foreign.append(COOKIE, HeaderValue::from_static("poste_session=secret-value"));
        assert!(has_session_cookie(&policy, &foreign));
        assert_eq!(cookie_header(&foreign).unwrap(), "name=Jos\u{c3}\u{a9}\u{a0}; poste_session=secret-value");
        assert_eq!(check_upgrade(&policy, &foreign, &nobody), Ok(Principal::Master));
        let twice = headers(&[(HOST, GOOD_HOST), (ORIGIN, GOOD_ORIGIN), (ORIGIN, "http://evil.example")]);
        assert!(!origin_allowed(&policy, &twice));
        // the first Host counts, as under node
        assert!(!host_allowed(&policy, &headers(&[(HOST, "evil.example"), (HOST, GOOD_HOST)])));
    }

    #[test]
    fn names_where_a_request_comes_from() {
        let mut phone = policy();
        allow_phone(&mut phone, NAME);
        let remote: IpAddr = "127.0.0.1".parse().unwrap();
        let from = |host: &str, forwarded: &str| client_address(&phone, &headers(&[(HOST, host), (HeaderName::from_static("x-forwarded-for"), forwarded)]), Some(remote));
        assert_eq!(from(NAME, " 100.64.0.7 , 10.0.0.1"), "100.64.0.7");
        assert_eq!(from(NAME, "fd7a:115c::1"), "fd7a:115c::1");
        assert_eq!(from(NAME, "<script>"), "127.0.0.1");
        assert_eq!(from(NAME, "1"), "127.0.0.1");
        assert_eq!(from(NAME, &"1".repeat(46)), "127.0.0.1");
        // only tailscale serve, under the phone's name, is believed
        assert_eq!(from(GOOD_HOST, "100.64.0.7"), "127.0.0.1");
        assert_eq!(client_address(&phone, &HeaderMap::new(), None), "");
    }

    /// The keys node derives from this made-up secret.
    #[test]
    fn derives_the_keys_node_derives() {
        let secret = Secret::from("made-up-secret-of-43-characters-for-a-test_".to_owned());
        let keys = |id: &str| [browser_key, computer_key, session_mcp_key, messenger_mcp_key, mod_key, secrets_key].map(|derive| derive(&secret, id).expose().to_owned());
        assert_eq!(
            keys("s1"),
            [
                "73395f2dda3ad07cb21c79b8930335c7",
                "cFazHZmdWP8lc0FjyEBRPGIoqksOd8GwnrPv22RtkIY",
                "yvxkBOUGCpNQg0XDwixqdlrvZqIAIkonY7-NnxC4jWg",
                "qg7R_IPssxubrkj314csYs7DjztnM0xTFsgcd-pXX_w",
                "9b0a859957899fab938451461e523ad6",
                "26d4eb33159cbc3dcf3bf4c237bfcc30",
            ]
        );
        assert_eq!(
            keys("é 🎉"),
            [
                "91b062f4f56f7eda520b9ba74f53887b",
                "EQ1LRscqx1rSqe9OihC1UTjMPVd3evqWSN2NhnGAuFE",
                "USfFa2rE0w5YXFIsEGgV6xteB5h5bVzNnX_AuA-io-4",
                "xZTEIc-4jzGrJcRb8AT0WSiCE415s0O1gQc_KtBBH98",
                "6bb856338d567bb8a7a0f6e875c56fe0",
                "a71f564136828bd3292ac90934e0d7b9",
            ]
        );
    }

    #[test]
    fn never_shows_the_secret() {
        let secret = Secret::from("made-up-secret-of-43-characters-for-a-test_".to_owned());
        let mut policy = loopback_policy(&[4848], secret.clone());
        allow_phone(&mut policy, NAME);
        let shown = format!("{policy:?} {:?} {:?} {:?}", session_cookie(&secret), device_cookie("dev1.token"), mod_key(&secret, "a"));
        assert!(!shown.contains("made-up-secret") && !shown.contains("dev1.token") && shown.contains("secret: Secret"), "{shown}");
    }
}
