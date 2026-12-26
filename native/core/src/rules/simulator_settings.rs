//! What is set on a session's simulator to test an app (shared/simulator-settings.ts).

use std::sync::LazyLock;

use fancy_regex::Regex;
use serde_json::Value;

use super::js;
use crate::protocol::TextSize;

/// iOS's text sizes, the smallest first; the last five are those of its accessibility settings.
pub const TEXT_SIZES: [TextSize; 12] = {
    use TextSize::*;
    [
        ExtraSmall,
        Small,
        Medium,
        Large,
        ExtraLarge,
        ExtraExtraLarge,
        ExtraExtraExtraLarge,
        AccessibilityMedium,
        AccessibilityLarge,
        AccessibilityExtraLarge,
        AccessibilityExtraExtraLarge,
        AccessibilityExtraExtraExtraLarge,
    ]
};
/// The permissions simctl can answer for an app.
pub const PERMISSIONS: [&str; 8] = ["photos", "location", "contacts", "calendar", "reminders", "microphone", "motion", "media-library"];
/// Those only an Android device answers for.
pub const ANDROID_PERMISSIONS: [&str; 2] = ["camera", "notifications"];
/// Where the device may be: a city, or a way it goes along.
pub const CITIES: [(&str, &str); 5] =
    [("paris", "48.8566,2.3522"), ("london", "51.5074,-0.1278"), ("newYork", "40.7128,-74.006"), ("sanFrancisco", "37.7749,-122.4194"), ("tokyo", "35.6762,139.6503")];
pub const ROUTES: [&str; 3] = ["City Run", "City Bicycle Ride", "Freeway Drive"];
/// What a push notification may weigh, for iOS.
pub const MAX_PAYLOAD: usize = 4096;
pub const MAX_URL: usize = 2000;
pub const MAX_MEDIA: usize = 20;
/// The ends of the names of what a device's photo library and contacts take.
pub const MEDIA: [&str; 9] = ["jpg", "jpeg", "png", "heic", "gif", "mp4", "mov", "m4v", "vcf"];

/// "45.18, 5.72" as simctl takes it, or none when it is no place on Earth.
pub fn place_of(text: &str) -> Option<String> {
    static PLAIN: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^-?[0-9]{1,3}(?:\.[0-9]{1,10})?$"));
    let parts: Vec<&str> = text.split(',').map(js::trim).collect();
    let [latitude, longitude] = parts[..] else { return None };
    let within = |part: &str, max: f64| PLAIN.is_match(part).unwrap_or(false) && part.parse::<f64>().is_ok_and(|number| number.abs() <= max);
    (within(latitude, 90.0) && within(longitude, 180.0)).then(|| format!("{latitude},{longitude}"))
}

pub fn is_route(place: &str) -> bool {
    ROUTES.contains(&place)
}

/// A web address or a link of an app; never a file of the computer, nor anything a command could read as an option.
pub fn openable_url(text: &str) -> Option<String> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| js::regex("(?i)^([a-z][a-z0-9+.-]*):"));
    let url = js::trim(text);
    if url.is_empty() || js::len(url) > MAX_URL || url.contains(|c| js::is_space(c) || c == '\0') {
        return None;
    }
    let scheme = SCHEME.captures(url).ok().flatten()?.get(1)?.as_str().to_lowercase();
    (!["file", "javascript", "data"].contains(&scheme.as_str())).then(|| url.to_owned())
}

/// Whether iOS takes this notification: an object with its `aps`, light enough.
pub fn push_payload(text: &str) -> bool {
    text.len() <= MAX_PAYLOAD && serde_json::from_str::<Value>(text).is_ok_and(|payload| payload.get("aps").is_some_and(|aps| aps.is_object() || aps.is_array()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_place_a_link_and_a_notification_only_in_their_shape() {
        assert_eq!(place_of(" 45.18, 5.72 ").as_deref(), Some("45.18,5.72"));
        for bad in ["91,0", "0,181", "a,b", "1,2,3", "1", ""] {
            assert_eq!(place_of(bad), None, "{bad}");
        }
        assert!(is_route("City Run") && !is_route("run"));
        assert_eq!(openable_url(" myapp://home ").as_deref(), Some("myapp://home"));
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "data:x", "--help", "a b:c", ""] {
            assert_eq!(openable_url(bad), None, "{bad}");
        }
        assert!(push_payload(r#"{"aps":{}}"#));
        for bad in [r#"{"aps":1}"#, r#"{"a":{}}"#, "[]", "null", "x"] {
            assert!(!push_payload(bad), "{bad}");
        }
        assert!(!push_payload(&format!(r#"{{"aps":{{"x":"{}"}}}}"#, "y".repeat(MAX_PAYLOAD))));
    }

    /// the permissions, sizes and places are those of the page
    #[test]
    fn lists_what_the_page_lists() {
        let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/simulator-settings.ts"));
        for word in TEXT_SIZES.iter().map(|size| size.as_str()).chain(PERMISSIONS).chain(ANDROID_PERMISSIONS).chain(ROUTES) {
            assert!(source.contains(&format!("'{word}'")), "{word}");
        }
        for (city, place) in CITIES {
            assert!(source.contains(&format!("{city}: '{place}'")), "{city}");
        }
    }
}
