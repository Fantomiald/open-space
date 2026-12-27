//! shared/places.ts, capabilities.ts and app-update.ts: how many sessions may be alive, what the server says it can do, and
//! what a restart of the app would cut short.

use crate::types::Capability;

/// How many sessions may be alive at once: the setting's default and bounds.
pub const DEFAULT_MAX_LIVE: u32 = 12;
pub const MIN_MAX_LIVE: u32 = 3;
pub const MAX_MAX_LIVE: u32 = 40;
/// The places kept for the sessions the user opens: runs of triggers and pipeline agents never take them.
pub const KEPT_PLACES: u32 = 2;

/// How many of the `max` places runs and pipeline agents may take: all but the kept ones, and always one.
pub fn shared_places(max: u32) -> u32 {
    max - KEPT_PLACES.min(max.saturating_sub(1))
}

/// What this server knows how to do, named and versioned, for the clients built apart from it (the mobile app), sent in
/// `hello.capabilities`. A name never changes meaning: a change an older client would misread takes the next number
/// (`protocol-2`), and the old name stays listed for as long as the server still serves it the old way.
///
/// - `protocol-N`: the WebSocket messages of shared/protocol.ts, as a client of that version reads and sends them.
/// - `seen-1`: how far the user read each session, shared between screens (`SessionInfo.seenSeq`, `{ t: 'seen' }`).
/// - `apns-1`: the native app's notifications (`apnsRegister`, `apnsUnregister`, `POST /device/deny`).
/// - `mobile-updates-1`: the native app's updates, served from this computer.
/// - `device-allow-1`: "Autoriser" from the native app's Live Activity (`POST /device/allow`, once, never always).
/// - `activity-push-1`: the native app's Live Activity and widget kept right once it is closed (`apnsActivity`).
/// - `rewind-1`: going back before a message or on from it in a new session, and the versions of the last answer (`cut` and
///   `uncut` events; `rewind`, `undoRewind`, `retry`, `showVersion`, `fork`).
/// - `computer-1`: another computer linked here: `unlinkMe`, `hello.version` and `hello.boot`.
pub const CAPABILITIES: [Capability; 8] = [
    Capability::Protocol1,
    Capability::Seen1,
    Capability::Apns1,
    Capability::MobileUpdates1,
    Capability::DeviceAllow1,
    Capability::ActivityPush1,
    Capability::Computer1,
    Capability::Rewind1,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Capability;

    /// keeps two for the sessions opened by hand, and always one for runs and pipelines
    #[test]
    fn keeps_two_places_for_the_user() {
        assert_eq!([12, 40, 3, 2, 1].map(shared_places), [10, 38, 1, 1, 1]);
        assert_eq!([DEFAULT_MAX_LIVE, MIN_MAX_LIVE, MAX_MAX_LIVE, KEPT_PLACES], [12, 3, 40, 2]);
    }

    /// names each one once, as a name and a version
    #[test]
    fn names_each_capability_once() {
        let words: Vec<&str> = CAPABILITIES.iter().map(Capability::as_str).collect();
        let mut once = words.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), words.len());
        for word in words {
            let (name, version) = word.rsplit_once('-').expect("a version");
            assert!(name.starts_with(|first: char| first.is_ascii_lowercase()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-'), "{word}");
            assert!(version.parse::<u32>().is_ok_and(|version| version > 0) && !version.starts_with('0'), "{word}");
        }
    }

    /// says a computer can be linked to it
    #[test]
    fn says_a_computer_can_be_linked() {
        assert!(CAPABILITIES.contains(&Capability::Computer1));
    }

    /// always lists a protocol version
    #[test]
    fn always_lists_a_protocol_version() {
        assert!(CAPABILITIES.iter().any(|capability| capability.as_str().starts_with("protocol-")));
    }
}
