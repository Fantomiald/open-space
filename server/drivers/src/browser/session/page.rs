//! What is said to a page and about it: keys, pictures, the field that has focus, a password prompt, a tab's address.

use std::collections::HashSet;

use bytes::Bytes;
use serde_json::{Value, json};
use shared::accounts::browser::modifiers;
use shared::types::{BrowserTab, KeyEvent};
use url::Url;

use crate::base::json::Json;

pub const BOUNDARY: &str = "frame";
/// The headers of a picture of the stream, written as soon as the one before ends ([`picture_part`]).
pub const PICTURE_HEAD: &str = "--frame\r\nContent-Type: image/jpeg\r\n\r\n";

/// A picture as written to the stream: its bytes, then the next one's headers. Chrome shows a part of a multipart stream
/// only once the next part's headers come (checked with Chrome 156), so a page that stood still showed the picture before
/// its last one, until something moved again: a sign-in step whose address had changed but whose page stayed on the last.
pub fn picture_part(data: &[u8]) -> Bytes {
    [data, b"\r\n", PICTURE_HEAD.as_bytes()].concat().into()
}

/// The field that has focus in a page, looked for down the frames of the page's own site and the web components (open shadow
/// roots): 'password', 'text' (another input, a text area, an editable element), 'frame' (the focus is in a frame of another
/// site, whose field is not checked) or false.
pub const FOCUSED_FIELD: &str = "(() => { let root = document; for (;;) { const at = root.activeElement; if (!at) return false;
  if (at.shadowRoot && at.shadowRoot.activeElement) { root = at.shadowRoot; continue; }
  if (at.tagName === 'IFRAME') { root = at.contentDocument; if (!root) return 'frame'; continue; }
  if (at.tagName === 'INPUT' && at.type === 'password') return 'password';
  if (at.isContentEditable || at.tagName === 'TEXTAREA') return 'text';
  return at.tagName === 'INPUT' && !['button', 'checkbox', 'color', 'file', 'hidden', 'image', 'radio', 'range', 'reset', 'submit'].includes(at.type) ? 'text' : false; } })()";

/// Windows virtual key codes of the keys that type no character (CDP needs them for Enter, the arrows…).
const KEY_CODES: [(&str, u32); 14] = [
    ("Backspace", 8),
    ("Tab", 9),
    ("Enter", 13),
    ("Escape", 27),
    (" ", 32),
    ("PageUp", 33),
    ("PageDown", 34),
    ("End", 35),
    ("Home", 36),
    ("ArrowLeft", 37),
    ("ArrowUp", 38),
    ("ArrowRight", 39),
    ("ArrowDown", 40),
    ("Delete", 46),
];
/// The editing shortcuts of macOS, which a headless browser does not map to commands by itself.
const MAC_COMMANDS: [(&str, &str); 5] = [("a", "selectAll"), ("c", "copy"), ("x", "cut"), ("v", "paste"), ("z", "undo")];

/// A key as CDP's Input.dispatchKeyEvent takes it.
pub fn key_event(kind: &KeyEvent, key: &str, code: &str, held: u32) -> Value {
    let down = *kind == KeyEvent::Down;
    let mut characters = key.chars();
    let (first, rest) = (characters.next(), characters.next());
    let printable = first.filter(|_| rest.is_none());
    let shortcut = held & (modifiers::CTRL | modifiers::META) != 0;
    // a letter or a digit is sent with its own key's code; other characters with none, since their character code is the
    // one of a key that types nothing (. is 46, Delete; ' and ( are 39 and 40, the arrows) and Chrome would run that key instead
    // ponytail: 0 for punctuation, the US layout's codes (190 for .) if a page ever reads them
    let virtual_key = KEY_CODES.iter().find(|(own, _)| *own == key).map(|(_, virtual_key)| *virtual_key);
    let virtual_key = virtual_key.or_else(|| printable.filter(char::is_ascii_alphanumeric).map(|letter| u32::from(letter.to_ascii_uppercase()))).unwrap_or(0);
    let text = if key == "Enter" { Some("\r") } else { printable.filter(|_| !shortcut).map(|_| key) };
    let kind = match (down, text) {
        (true, Some(_)) => "keyDown",
        (true, None) => "rawKeyDown",
        (false, _) => "keyUp",
    };
    let mut event = json!({ "type": kind, "key": key, "code": code, "windowsVirtualKeyCode": virtual_key, "modifiers": held });
    if let Some(text) = text.filter(|_| down) {
        event["text"] = text.into();
        event["unmodifiedText"] = text.into();
    }
    let lower = key.to_lowercase();
    if let Some((_, command)) = MAC_COMMANDS.iter().find(|(own, _)| down && held == modifiers::META && *own == lower) {
        event["commands"] = json!([command]);
    }
    event
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

/// The zoom a key asks for, as in a browser: with Ctrl or Command, never with Alt (Ctrl and Alt are AltGr on Windows).
pub fn zoom_key(key: &str, code: &str, held: u32) -> Option<Zoom> {
    // CDP's bits: modifiers has no name for these two
    const ALT: u32 = 1;
    const SHIFT: u32 = 8;
    if held & (modifiers::CTRL | modifiers::META) == 0 || held & ALT != 0 {
        return None;
    }
    match (key, code) {
        ("+" | "=", _) => Some(Zoom::In),
        ("-" | "_", _) => Some(Zoom::Out),
        ("0", _) | (_, "Numpad0") => Some(Zoom::Reset),
        (_, "NumpadAdd") => Some(Zoom::In),
        (_, "NumpadSubtract") => Some(Zoom::Out),
        // a French keyboard gives another character there
        (_, "Digit0") if held & SHIFT == 0 => Some(Zoom::Reset),
        _ => None,
    }
}

/// What `os-secret auth` answers a password prompt met on the way to a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthAnswer {
    Login,
    Refused,
    Elsewhere,
}

/// The login when the site's own host asks (any scheme or port: http://site sending to https://site is asked again), once
/// per origin; the same origin asking again has refused it; another host or a proxy never gets it.
pub fn auth_answer(site: &str, challenge: &Json, answered: &HashSet<String>) -> AuthAnswer {
    let origin = challenge.get("origin").and_then(Value::as_str).unwrap_or_default();
    let host = |address: &str| Url::parse(address).ok().map(|url| url.host_str().map(str::to_owned));
    let same_host = host(origin).is_some_and(|asking| host(site) == Some(asking));
    if challenge.get("source").and_then(Value::as_str) != Some("Server") || !same_host {
        AuthAnswer::Elsewhere
    } else if answered.contains(origin) {
        AuthAnswer::Refused
    } else {
        AuthAnswer::Login
    }
}

/// Whether `address` is on the site (scheme, host and port) of `url`, under its path.
fn on_site(address: &str, url: &str) -> bool {
    let (Ok(at), Ok(wanted)) = (Url::parse(address), Url::parse(url)) else {
        return false;
    };
    at.origin().ascii_serialization() == wanted.origin().ascii_serialization() && at.path().starts_with(wanted.path())
}

/// The tab `os-secret type` types into: the first on the site of `url`, else (no `url`) the only one. Never the one the view
/// shows: a tab a page opened becomes it, while the agent goes on in its own (Playwright stays there), so it may be another
/// site's.
pub fn typing_tab<'a>(tabs: &'a [BrowserTab], url: &str) -> Option<&'a BrowserTab> {
    if url.is_empty() { tabs.first().filter(|_| tabs.len() == 1) } else { tabs.iter().find(|tab| on_site(&tab.url, url)) }
}

/// A tab's address as `os-secret` tells it back: without its query nor fragment, which may hold a token.
pub fn short_address(url: &str) -> String {
    let bare = || url.split(['?', '#']).next().unwrap_or_default().to_owned();
    let Ok(at) = Url::parse(url) else {
        return bare();
    };
    let origin = at.origin().ascii_serialization();
    if origin == "null" { bare() } else { format!("{origin}{}", at.path()) }
}
