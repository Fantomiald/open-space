//! shared/places.ts, capabilities.ts and app-update.ts: how many sessions may be alive, what the server says it can do, and
//! what a restart of the app would cut short.

use crate::types::{Capability, SessionInfo, SessionState};

/// How many sessions may be alive at once: the setting's default and bounds.
pub const DEFAULT_MAX_LIVE: u32 = 12;
pub const MIN_MAX_LIVE: u32 = 3;
pub const MAX_MAX_LIVE: u32 = 40;
/// The places kept for the sessions the user opens: runs of triggers and pipeline agents never take them.
pub const KEPT_PLACES: u32 = 2;
/// an estimate for one live session with its helper processes; one that compiles takes several times more
pub const SESSION_MEMORY_MB: u32 = 500;

/// How many of the `max` places runs and pipeline agents may take: all but the kept ones, and always one.
pub fn shared_places(max: u32) -> u32 {
    max - KEPT_PLACES.min(max.saturating_sub(1))
}

/// `max` sessions would need more than half of the computer's memory.
pub fn heavy_for(max: u32, total_memory_bytes: f64) -> bool {
    f64::from(max) * f64::from(SESSION_MEMORY_MB) * 1024.0 * 1024.0 > total_memory_bytes / 2.0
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

/// The sessions a restart of the app would cut short: a turn, a sub-agent, a background command or a planned wake-up.
pub fn busy_sessions(sessions: &[SessionInfo]) -> Vec<&SessionInfo> {
    let busy = |session: &&SessionInfo| {
        matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
            || !session.subagents.is_empty()
            || session.background.as_ref().is_some_and(|tasks| !tasks.is_empty())
            || session.scheduled.is_some_and(|count| count.0 != 0.0)
    };
    sessions.iter().filter(busy).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::types::{Capability, SessionInfo};

    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    /// keeps two for the sessions opened by hand, and always one for runs and pipelines
    #[test]
    fn keeps_two_places_for_the_user() {
        assert_eq!([12, 40, 3, 2, 1].map(shared_places), [10, 38, 1, 1, 1]);
        assert_eq!([DEFAULT_MAX_LIVE, MIN_MAX_LIVE, MAX_MAX_LIVE, KEPT_PLACES], [12, 3, 40, 2]);
    }

    /// calls a number heavy when its sessions would need more than half of the memory
    #[test]
    fn calls_a_number_heavy_past_half_the_memory() {
        let heavy = [(16, 16.0), (17, 16.0), (24, 24.0), (25, 24.0)].map(|(max, memory)| heavy_for(max, memory * GB));
        assert_eq!(heavy, [false, true, false, true]);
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

    fn session(extra: Value) -> SessionInfo {
        let mut raw = json!({ "id": "s", "name": "Lina", "cwd": "/w", "model": "", "activeModel": "", "permissionMode": "auto", "state": "wait", "stateSince": 0,
            "createdAt": 0, "turns": 1, "permissions": [], "subagents": [], "command": "", "lastMessage": "", "resumable": true, "lastSeq": 1 });
        for (key, value) in extra.as_object().expect("fields") {
            raw[key] = value.clone();
        }
        serde_json::from_value(raw).expect("a session")
    }

    fn busy(sessions: &[SessionInfo]) -> Vec<&str> {
        busy_sessions(sessions).iter().map(|session| session.id.as_str()).collect()
    }

    /// finds the sessions with a turn under way
    #[test]
    fn finds_the_sessions_with_a_turn_under_way() {
        assert!(busy(&[session(json!({})), session(json!({ "state": "closed" })), session(json!({ "state": "error" }))]).is_empty());
        for state in ["starting", "work", "perm"] {
            assert_eq!(busy(&[session(json!({})), session(json!({ "id": "b", "state": state }))]), ["b"], "{state}");
        }
    }

    /// counts the sub-agents, the background commands and the planned wake-ups as work too
    #[test]
    fn counts_what_runs_beside_the_turn() {
        assert_eq!(busy(&[session(json!({ "subagents": [{ "id": "t1", "name": "Bob", "type": "Explore" }] }))]).len(), 1);
        assert_eq!(busy(&[session(json!({ "background": [{ "id": "b1", "description": "npm run dev" }] }))]).len(), 1);
        assert_eq!(busy(&[session(json!({ "scheduled": 1 }))]).len(), 1);
        assert!(busy(&[session(json!({ "scheduled": 0, "background": [] }))]).is_empty());
    }
}
