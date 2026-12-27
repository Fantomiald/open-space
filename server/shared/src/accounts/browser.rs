//! shared/browser.ts and pwa.ts: the browser each session may drive, and what the installed app's service worker keeps.

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;
use url::Url;

use super::js;
use super::providers::once;
use crate::types::{BrowserFormat, BrowserState, CacheRule};

// ── A session's browser (browser.ts) ────────────────────────────────────────

/// Which browser of a session: its own (lane 0, driven by its Playwright server) or the one of its nth tester, a sub-agent
/// with a browser of its own (lane n). Used as the key of the browsers, in the server and in the page.
pub fn browser_id(session_id: &str, lane: u32) -> String {
    if lane == 0 { session_id.to_owned() } else { format!("{session_id}.{lane}") }
}

/// The lane of a session's view of the shared browser: the one signed in to the user's own accounts.
pub const SHARED_LANE: u32 = 99;
/// The lane of the user's own Chrome in a session's Browser view: no browser of Snowkite's, what the agent last saw there.
pub const CHROME_LANE: u32 = 98;
/// The name of the server `claude --chrome` adds, on the user's own Chrome: its tools' prefix.
pub const CHROME_SERVER: &str = "claude-in-chrome";
/// The name of the session's Playwright server on the shared browser, its tools' prefix.
pub const SHARED_SERVER: &str = "shared-browser";
/// The name of the session's Playwright server on its own browser when the user has none of theirs.
pub const PLAYWRIGHT_SERVER: &str = "playwright";

pub fn session_of_browser(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

pub fn lane_of(id: &str) -> u32 {
    id.split('.').nth(1).and_then(|lane| lane.parse().ok()).unwrap_or(0)
}

/// The lanes of a session's running browsers, its own first.
pub fn lanes_of(ids: &[String], session_id: &str) -> Vec<u32> {
    let mut lanes: Vec<u32> = ids.iter().filter(|id| session_of_browser(id) == session_id).map(|id| lane_of(id)).collect();
    lanes.sort_unstable();
    lanes
}

/// The most sites the user may keep in the shared browser (Preferences.keptSites), on top of Google's.
pub const MAX_KEPT_SITES: usize = 50;

/// The pattern written in the source: it compiles, or a test of this file says so.
fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

fn matches(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

/// A site whose logins the shared browser keeps, as typed in the settings: its host name in lower case. A plain host name of
/// two labels or more, the last one not a number (no IP, scheme, port, path nor wildcard).
// ponytail: no public suffix list, so "co.uk" passes; it only widens what the user's own browser keeps.
pub fn kept_site_of(typed: &str) -> Option<String> {
    static KEPT_SITE: LazyLock<Regex> = LazyLock::new(|| regex(r"^(?=.{1,253}$)(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z](?:[a-z0-9-]{0,61}[a-z0-9])?$"));
    let host = js::trim(typed).to_lowercase();
    matches(&KEPT_SITE, &host).then_some(host)
}

/// The user's kept sites from untrusted input: the valid ones, once each, MAX_KEPT_SITES at most.
pub fn kept_sites_of(list: &[Value]) -> Vec<String> {
    let mut kept = once(list.iter().filter_map(Value::as_str).filter_map(kept_site_of));
    kept.truncate(MAX_KEPT_SITES);
    kept
}

/// The screen the browser's pages lay out for. `scale`: the picture's pixels per page pixel, sharp enough in a view smaller
/// than the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub mobile: bool,
}

/// `FORMATS[format]`, the desktop's for one this version does not know.
pub fn screen_of(format: &BrowserFormat) -> Screen {
    if *format == BrowserFormat::Mobile { Screen { width: 390, height: 844, scale: 2, mobile: true } } else { Screen { width: 1920, height: 1080, scale: 1, mobile: false } }
}

/// below this width, a page reads as laid out for a phone
const PHONE_WIDTH: f64 = 768.0;

/// The format the shown page looks like: its agent may have resized it since the one picked.
pub fn shown_format(state: &BrowserState) -> BrowserFormat {
    match &state.size {
        Some(size) if size.width.0 < PHONE_WIDTH => BrowserFormat::Mobile,
        Some(_) => BrowserFormat::Desktop,
        None => state.format.clone(),
    }
}

/// Bits of CDP's `modifiers`.
pub mod modifiers {
    pub const ALT: u32 = 1;
    pub const CTRL: u32 = 2;
    pub const META: u32 = 4;
    pub const SHIFT: u32 = 8;
}

/// `encodeURIComponent(text)`.
fn encoded(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

/// What the address bar opens: a web address as typed, a local one in http ("localhost:5173"), a host in https, anything
/// else searched for. Other schemes (file:, javascript:, chrome:) are refused.
pub fn address_of(typed: &str) -> Option<String> {
    static LOCAL: LazyLock<Regex> = LazyLock::new(|| regex(r"^(localhost|127(\.[0-9]+){3}|0\.0\.0\.0|\[::1\]|[a-z0-9_-]+:[0-9]+)(:[0-9]+)?([/?#]|$)"));
    static HOST: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-z0-9_-]+(\.[a-z0-9_-]+)+(:[0-9]+)?([/?#]|$)"));
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| regex(r"^[a-z][a-z0-9_+.-]*:"));
    let text = js::trim(typed);
    if text.is_empty() {
        return None;
    }
    // the patterns read an address in any case
    let lower = text.to_ascii_lowercase();
    let web = ["http://", "https://"].iter().any(|start| lower.strip_prefix(start).is_some_and(|rest| rest.starts_with(|first| !js::is_space(first))));
    let search = || Some(format!("https://www.google.com/search?q={}", encoded(text)));
    if web || lower == "about:blank" {
        Some(text.to_owned())
    } else if text.contains(js::is_space) {
        search()
    } else if matches(&LOCAL, &lower) {
        Some(format!("http://{text}"))
    } else if matches(&HOST, &lower) {
        Some(format!("https://{text}"))
    } else if matches(&SCHEME, &lower) {
        None
    } else {
        search()
    }
}

// ── The installed app (pwa.ts) ──────────────────────────────────────────────

pub const SERVICE_WORKER: &str = "/sw.js";
pub const MANIFEST: &str = "/manifest.webmanifest";
/// The page a launch from the home screen opens, kept to open on when the computer cannot be reached.
pub const SHELL: &str = "/";
pub const APPLE_TOUCH_ICON: &str = "/apple-touch-icon.png";

/// An icon of the manifest.
#[derive(Debug, Clone, Copy)]
pub struct Icon {
    pub src: &'static str,
    pub sizes: &'static str,
    pub kind: &'static str,
    pub purpose: Option<&'static str>,
}

/// The manifest's icons (public/): the favicon drawn at any size, PNGs for the systems that want them, one with room to be
/// cut round.
pub const ICONS: [Icon; 4] = [
    Icon { src: "/favicon.svg", sizes: "any", kind: "image/svg+xml", purpose: None },
    Icon { src: "/icon-192.png", sizes: "192x192", kind: "image/png", purpose: None },
    Icon { src: "/icon-512.png", sizes: "512x512", kind: "image/png", purpose: None },
    Icon { src: "/icon-maskable-512.png", sizes: "512x512", kind: "image/png", purpose: Some("maskable") },
];

/// Vite's output, named by content: a name never comes back with other bytes.
const ASSETS: &str = "/assets/";

/// The worker's caches, one per build: `open-space-<version>-<build>`.
const CACHE_PREFIX: &str = "open-space-";

pub fn cache_name(version: &str, build: &str) -> String {
    format!("{CACHE_PREFIX}{version}-{build}")
}

/// Of a site's caches, the worker's: all of them when the device is unlinked.
pub fn our_caches(names: &[String]) -> Vec<String> {
    names.iter().filter(|name| name.starts_with(CACHE_PREFIX)).cloned().collect()
}

/// The worker's caches of older builds, once a new one runs.
pub fn stale_caches(names: &[String], current: &str) -> Vec<String> {
    our_caches(names).into_iter().filter(|name| name != current).collect()
}

/// What the worker does with a request: `pass` leaves it to the browser as if there were no worker; `shell`, the app's page
/// opened, asks the network first and falls back on the kept page; `asset`, a compiled file, is taken from the cache first;
/// `static`, the manifest and the icons, from the network first.
pub fn cache_rule(method: &str, url: &str, mode: &str, origin: &str) -> CacheRule {
    let parsed = Url::parse(url).ok().filter(|url| method == "GET" && url.origin().ascii_serialization() == origin);
    let Some(url) = parsed else {
        return CacheRule::Pass;
    };
    let path = url.path();
    if mode == "navigate" {
        return if path == SHELL { CacheRule::Shell } else { CacheRule::Pass };
    }
    if path.starts_with(ASSETS) {
        return CacheRule::Asset;
    }
    let kept = path == MANIFEST || path == APPLE_TOUCH_ICON || ICONS.iter().any(|icon| icon.src == path);
    if kept { CacheRule::Static } else { CacheRule::Pass }
}

/// Whether a response may be kept: a whole, plain 200 of this site, never a refusal, a redirect, a part or another site's.
/// A compiled file is never a page: the server answers an unknown /assets/ name with the app's page and a 200.
pub fn keepable(status: u16, kind: &str, redirected: bool, content_type: Option<&str>, rule: Option<&CacheRule>) -> bool {
    let page = content_type.is_some_and(|content_type| content_type.to_ascii_lowercase().contains("text/html"));
    status == 200 && kind == "basic" && !redirected && !(rule == Some(&CacheRule::Asset) && page)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::types::{BrowserFormat, BrowserState, CacheRule, Num, PageSize};

    const ORIGIN: &str = "https://studio.tail0000aa.ts.net";

    fn rule(method: &str, url: &str, mode: &str) -> CacheRule {
        cache_rule(method, url, mode, ORIGIN)
    }

    fn get(path: &str) -> CacheRule {
        rule("GET", &format!("{ORIGIN}{path}"), "cors")
    }

    fn opened(path: &str) -> CacheRule {
        rule("GET", &format!("{ORIGIN}{path}"), "navigate")
    }

    /// leaves to the network whatever carries a session’s data, the pairing, or another site
    #[test]
    fn leaves_private_requests_to_the_network() {
        for (method, path) in [("POST", "/upload"), ("POST", "/device/challenge"), ("PUT", "/assets/index-abc.js")] {
            assert_eq!(rule(method, &format!("{ORIGIN}{path}"), "cors"), CacheRule::Pass, "{method} {path}");
        }
        for path in [
            "/ws",
            "/ws?proof=x",
            "/files/s1/photo.png",
            "/uploads/abc.png",
            "/attachments/abc.png",
            "/browser/s1/view",
            "/link",
            "/link/claim",
            "/device/challenge",
            "/pair",
            "/setup",
            "/sounds/error.wav",
            "/pages/s1/index.html",
            "/secrets/x",
            "/sw.js",
        ] {
            assert_eq!(get(path), CacheRule::Pass, "{path}");
        }
        for path in ["/link", "/files/s1/photo.png", "/attachments/abc.html", "/pair?secret=x"] {
            assert_eq!(opened(path), CacheRule::Pass, "{path}");
        }
        assert_eq!(rule("GET", "https://cdn.example/assets/index-abc.js", "cors"), CacheRule::Pass);
        assert_eq!(rule("GET", "https://cdn.example/", "navigate"), CacheRule::Pass);
        assert_eq!(rule("GET", "not a url", "cors"), CacheRule::Pass);
    }

    /// opens the app from the network first, and keeps the compiled files, the manifest and the icons
    #[test]
    fn keeps_the_compiled_files() {
        assert_eq!(opened("/"), CacheRule::Shell);
        assert_eq!(opened("/?session=s1"), CacheRule::Shell);
        assert_eq!(get("/assets/index-abc.js"), CacheRule::Asset);
        assert_eq!(get("/assets/pixelify-sans-latin-500-normal-abc.woff2"), CacheRule::Asset);
        for path in ["/manifest.webmanifest", "/favicon.svg", "/favicon.svg?v=3", "/icon-192.png", "/icon-512.png", "/icon-maskable-512.png", "/apple-touch-icon.png"] {
            assert_eq!(get(path), CacheRule::Static, "{path}");
        }
    }

    /// keeps a plain 200 only: never a refusal, a redirect to /link, a part or another site’s answer
    #[test]
    fn keeps_a_plain_200_only() {
        assert!(keepable(200, "basic", false, None, None));
        for (status, kind, redirected) in [
            (401, "basic", false),
            (403, "basic", false),
            (404, "basic", false),
            (0, "opaqueredirect", false),
            (200, "basic", true),
            (206, "basic", false),
            (0, "opaque", false),
            (200, "cors", false),
        ] {
            assert!(!keepable(status, kind, redirected, None, None), "{status} {kind} {redirected}");
        }
    }

    /// keeps no page as a compiled file: the server answers a missing /assets/ name with the app’s page and a 200
    #[test]
    fn keeps_no_page_as_a_compiled_file() {
        let page = Some("text/html; charset=utf-8");
        assert!(!keepable(200, "basic", false, page, Some(&CacheRule::Asset)));
        assert!(keepable(200, "basic", false, page, Some(&CacheRule::Shell)));
        assert!(keepable(200, "basic", false, Some("text/javascript"), Some(&CacheRule::Asset)));
    }

    /// drops the caches of older builds and keeps the running one’s, never another of the site’s caches
    #[test]
    fn drops_the_caches_of_older_builds() {
        let current = cache_name("1.38.0", "b2");
        let older = [cache_name("1.37.6", "a1"), cache_name("1.38.0", "b1")];
        let names = [older[0].clone(), older[1].clone(), current.clone(), "a-mod-cache".to_owned()];
        assert_eq!(stale_caches(&names, &current), older);
        assert_eq!(our_caches(&names), names[..3]);
    }

    #[test]
    fn names_a_sessions_browsers_and_its_lanes() {
        assert_eq!((browser_id("s1", 0), browser_id("s1", 2)), ("s1".to_owned(), "s1.2".to_owned()));
        assert_eq!((session_of_browser("s1.2"), lane_of("s1.2"), lane_of("s1")), ("s1", 2, 0));
        let ids = ["s1.99", "s2.1", "s1", "s1.2"].map(str::to_owned);
        assert_eq!(lanes_of(&ids, "s1"), [0, 2, SHARED_LANE]);
    }

    #[test]
    fn keeps_a_plain_host_name_and_nothing_else() {
        assert_eq!(kept_site_of(" Jira.Example.COM "), Some("jira.example.com".to_owned()));
        for refused in ["localhost", "10.0.0.1", "https://a.com", "a.com/x", "a.com:80", "*.a.com", "-a.com", ""] {
            assert_eq!(kept_site_of(refused), None, "{refused}");
        }
        let mut many: Vec<serde_json::Value> = vec![json!(7), json!("A.com"), json!("a.com")];
        many.extend((0..60).map(|index| json!(format!("s{index}.com"))));
        let kept = kept_sites_of(&many);
        assert_eq!((kept.len(), kept[0].as_str(), kept[1].as_str()), (MAX_KEPT_SITES, "a.com", "s0.com"));
    }

    #[test]
    fn opens_what_the_address_bar_was_given() {
        let cases = [
            ("https://a.com/x", Some("https://a.com/x")),
            ("HTTP://a", Some("HTTP://a")),
            ("about:blank", Some("about:blank")),
            ("localhost:5173", Some("http://localhost:5173")),
            ("127.0.0.1/x", Some("http://127.0.0.1/x")),
            ("box:8080", Some("http://box:8080")),
            ("example.com/a?b", Some("https://example.com/a?b")),
            ("what is 1+1 & é", Some("https://www.google.com/search?q=what%20is%201%2B1%20%26%20%C3%A9")),
            ("cats!", Some("https://www.google.com/search?q=cats!")),
            ("file:///etc/passwd", None),
            ("javascript:alert(1)", None),
            ("chrome://settings", None),
            ("   ", None),
        ];
        for (typed, opened) in cases {
            assert_eq!(address_of(typed).as_deref(), opened, "{typed}");
        }
    }

    #[test]
    fn shows_the_format_the_page_looks_like() {
        let state = |width: Option<f64>| BrowserState {
            tabs: Vec::new(),
            active: None,
            format: BrowserFormat::Desktop,
            size: width.map(|width| PageSize { width: Num(width), height: Num(800.0) }),
            pointer: None,
            typing: false,
            password: None,
            typing_checks: None,
        };
        assert_eq!(shown_format(&state(Some(390.0))), BrowserFormat::Mobile);
        assert_eq!(shown_format(&state(Some(768.0))), BrowserFormat::Desktop);
        assert_eq!(shown_format(&state(None)), BrowserFormat::Desktop);
    }
}
