//! shared/capabilities.ts: what the server says it can do.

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
/// - `rewind-1`: going back before a message or on from it in a new session, and the versions of the last answer.
/// - `computer-1`: another computer linked here: `unlinkMe`, `hello.version` and `hello.boot`.
pub const CAPABILITIES: [&str; 8] = ["protocol-1", "seen-1", "apns-1", "mobile-updates-1", "device-allow-1", "activity-push-1", "computer-1", "rewind-1"];

#[cfg(test)]
mod tests {
    use super::*;

    /// names each one once, as a name and a version
    #[test]
    fn names_each_capability_once() {
        let mut once = CAPABILITIES.to_vec();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), CAPABILITIES.len());
        for word in CAPABILITIES {
            let (name, version) = word.rsplit_once('-').expect("a version");
            assert!(name.starts_with(|first: char| first.is_ascii_lowercase()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-'), "{word}");
            assert!(version.parse::<u32>().is_ok_and(|version| version > 0) && !version.starts_with('0'), "{word}");
        }
    }

    /// says a computer can be linked to it
    #[test]
    fn says_a_computer_can_be_linked() {
        assert!(CAPABILITIES.contains(&"computer-1"));
    }

    /// always lists a protocol version
    #[test]
    fn always_lists_a_protocol_version() {
        assert!(CAPABILITIES.iter().any(|capability| capability.starts_with("protocol-")));
    }

    #[test]
    fn lists_what_the_server_of_today_lists() {
        let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/capabilities.ts"));
        let listed = source.split("export const CAPABILITIES = [").nth(1).and_then(|rest| rest.split(']').next()).expect("the list");
        let words: Vec<&str> = listed.split(',').map(|word| word.trim().trim_matches('\'')).collect();
        assert_eq!(words, CAPABILITIES);
    }
}
