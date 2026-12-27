//! A session's simulators: which device is which (shared/simulator.ts).

use crate::protocol::{SimulatorFold, SimulatorKey};

/// The lane of a session's simulator among its floating pictures: no browser of the app's.
pub const SIMULATOR_LANE: u64 = 97;
/// The devices a session may have side by side.
pub const MAX_SIMULATORS: usize = 3;
/// Before the name of an Android emulator, in the place of an iOS device's identifier.
pub const AVD_PREFIX: &str = "avd:";
/// The longest text typed or pasted at once.
pub const MAX_SIMULATOR_TEXT: usize = 10_000;
pub const SIMULATOR_FOLDS: [SimulatorFold; 3] = [SimulatorFold::Closed, SimulatorFold::Book, SimulatorFold::Open];
/// The keys sent by name; any other text goes as text.
pub const SIMULATOR_KEYS: [SimulatorKey; 9] = {
    use SimulatorKey::*;
    [Enter, Escape, Backspace, Delete, Tab, ArrowUp, ArrowDown, ArrowLeft, ArrowRight]
};

shape!(
    /// An iOS device's identifier, or an Android emulator's name.
    pub fn is_udid = r"^(?:[0-9A-F]{8}(?:-[0-9A-F]{4}){3}-[0-9A-F]{12}|avd:[A-Za-z0-9][A-Za-z0-9._-]{0,99})$"
);

pub fn is_android(udid: &str) -> bool {
    udid.starts_with(AVD_PREFIX)
}

/// Which device of a session: its own (0), or one put beside it.
pub fn simulator_id(session: &str, place: u64) -> String {
    if place == 0 { session.to_owned() } else { format!("{session}.{place}") }
}

pub fn session_of_simulator(id: &str) -> &str {
    id.split('.').next().unwrap_or(id)
}

pub fn place_of_simulator(id: &str) -> u64 {
    id.split('.').nth(1).and_then(|place| place.parse().ok()).unwrap_or(0)
}

/// The devices of a session among those running, its own first.
pub fn simulators_of<'a>(ids: &[&'a str], session: &str) -> Vec<&'a str> {
    let mut own: Vec<&str> = ids.iter().copied().filter(|id| session_of_simulator(id) == session).collect();
    own.sort_by_key(|id| place_of_simulator(id));
    own
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_devices_of_a_session() {
        let ids = ["s.2", "other", "s", "s.1"];
        assert_eq!(simulators_of(&ids, "s"), ["s", "s.1", "s.2"]);
        assert_eq!((simulator_id("s", 0), simulator_id("s", 2)), ("s".to_owned(), "s.2".to_owned()));
        assert!(is_udid("11111111-2222-3333-4444-555555555555") && is_udid("avd:Pixel_9") && !is_udid("all") && !is_udid("avd:-x"));
        assert!(is_android("avd:Pixel_9") && !is_android("11111111-2222-3333-4444-555555555555"));
    }
}
