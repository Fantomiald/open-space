//! shared/simulator.ts, simulator-app.ts and simulator-settings.ts, as far as a message of a page is checked against
//! them: what may become an argument of a command of the simulator.

use serde_json::Value;

use super::js;

/// The longest text typed or pasted at once.
pub const MAX_SIMULATOR_TEXT: usize = 10_000;
/// What a push notification may weigh, for iOS.
const MAX_PAYLOAD: usize = 4096;
const MAX_URL: usize = 2000;
pub const MAX_MEDIA: usize = 20;
const ROUTES: [&str; 3] = ["City Run", "City Bicycle Ride", "Freeway Drive"];

/// `head`, then letters, digits and any of `others`, `max` in all.
fn is_name(name: &str, others: &[u8], max: usize) -> bool {
    name.len() <= max && name.starts_with(|first: char| first.is_ascii_alphanumeric()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || others.contains(&byte))
}

/// `8-4-4-4-12` of `digit`.
fn is_uuid(id: &str, digit: fn(u8) -> bool) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { byte == b'-' } else { digit(byte) })
}

/// A device's identifier, as simctl gives it, or an Android emulator's name after "avd:".
pub fn is_udid(udid: &str) -> bool {
    match udid.strip_prefix("avd:") {
        Some(name) => is_name(name, b"._-", 100),
        None => is_uuid(udid, |byte| matches!(byte, b'0'..=b'9' | b'A'..=b'F')),
    }
}

/// An app's identifier, never an option of a command.
pub fn is_bundle_id(id: &str) -> bool {
    is_name(id, b"._-", 255)
}

/// An app dropped on the page: the folder its files were sent under.
pub fn is_app_upload(id: &str) -> bool {
    is_uuid(id, |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// `^-?\d{1,3}(?:\.\d{1,10})?$`
fn is_plain(number: &str) -> bool {
    let digits = |part: &str, max: usize| (1..=max).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());
    let number = number.strip_prefix('-').unwrap_or(number);
    match number.split_once('.') {
        Some((whole, rest)) => digits(whole, 3) && digits(rest, 10),
        None => digits(number, 3),
    }
}

/// "45.18, 5.72" as simctl takes it, or None when it is no place on Earth.
pub fn place_of(text: &str) -> Option<String> {
    let (latitude, longitude) = text.split_once(',')?;
    let (latitude, longitude) = (js::trim(latitude), js::trim(longitude));
    let within = |number: &str, max: f64| is_plain(number) && number.parse::<f64>().is_ok_and(|found| found.abs() <= max);
    (within(latitude, 90.0) && within(longitude, 180.0)).then(|| format!("{latitude},{longitude}"))
}

pub fn is_route(place: &str) -> bool {
    ROUTES.contains(&place)
}

/// A web address or a link of an app; never a file of the computer, nor anything a command could read as an option.
pub fn openable_url(text: &str) -> Option<String> {
    let url = js::trim(text);
    if url.is_empty() || js::len(url) > MAX_URL || url.contains(|c: char| c == '\0' || js::is_space(c)) {
        return None;
    }
    let (scheme, _) = url.split_once(':')?;
    let named = scheme.starts_with(|first: char| first.is_ascii_alphabetic()) && scheme.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte));
    let scheme = scheme.to_ascii_lowercase();
    (named && !["file", "javascript", "data"].contains(&scheme.as_str())).then(|| url.to_owned())
}

/// A notification iOS takes: an object with its `aps`, light enough; its text as sent, or None.
pub fn push_payload(text: &str) -> Option<String> {
    let payload: Value = serde_json::from_str(text).ok().filter(|_| text.len() <= MAX_PAYLOAD)?;
    let aps = &payload.as_object()?.get("aps")?;
    (aps.is_object() || aps.is_array()).then(|| text.to_owned())
}
