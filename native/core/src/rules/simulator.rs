//! A session's simulators: which device is which, and the screen turned (shared/simulator.ts).

use crate::protocol::{SimulatorFold, SimulatorKey, SimulatorOrientation};

/// The lane of a session's simulator among its floating pictures: no browser of the app's.
pub const SIMULATOR_LANE: u64 = 97;
/// The devices a session may have side by side.
pub const MAX_SIMULATORS: usize = 3;
/// Before the name of an Android emulator, in the place of an iOS device's identifier.
pub const AVD_PREFIX: &str = "avd:";
/// The longest film, stopped there on its own.
pub const MAX_FILM_MS: f64 = 10.0 * 60_000.0;
/// The longest text typed or pasted at once.
pub const MAX_SIMULATOR_TEXT: usize = 10_000;
pub const SIMULATOR_FOLDS: [SimulatorFold; 3] = [SimulatorFold::Closed, SimulatorFold::Book, SimulatorFold::Open];
/// The keys sent by name; any other text goes as text.
pub const SIMULATOR_KEYS: [SimulatorKey; 9] = {
    use SimulatorKey::*;
    [Enter, Escape, Backspace, Delete, Tab, ArrowUp, ArrowDown, ArrowLeft, ArrowRight]
};
/// The other buttons of the device, and its list of open apps, by the kind of their action.
pub const SIMULATOR_BUTTONS: [&str; 4] = ["lock", "appSwitcher", "volumeUp", "volumeDown"];
/// The buttons that go to every device of a session at once, when its gestures do.
pub const SHARED_BUTTONS: [&str; 7] = ["home", "back", "rotate", "lock", "appSwitcher", "volumeUp", "volumeDown"];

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

/// The fold nearest to the angle of its hinge.
pub fn fold_at(degrees: f64) -> SimulatorFold {
    if degrees < 65.0 {
        SimulatorFold::Closed
    } else if degrees < 155.0 {
        SimulatorFold::Book
    } else {
        SimulatorFold::Open
    }
}

/// A point of the screen as shown, on the upright screen the simulator reads.
pub fn upright_point(orientation: &SimulatorOrientation, x: f64, y: f64) -> (f64, f64) {
    if *orientation == SimulatorOrientation::LandscapeLeft { (y, 1.0 - x) } else { (x, y) }
}

/// A move over the screen as shown, on the upright screen.
pub fn upright_delta(orientation: &SimulatorOrientation, dx: f64, dy: f64) -> (f64, f64) {
    if *orientation == SimulatorOrientation::LandscapeLeft { (dy, -dx) } else { (dx, dy) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{SimulatorFold, SimulatorOrientation};

    #[test]
    fn names_the_devices_of_a_session_and_reads_the_screen_turned() {
        let ids = ["s.2", "other", "s", "s.1"];
        assert_eq!(simulators_of(&ids, "s"), ["s", "s.1", "s.2"]);
        assert_eq!((simulator_id("s", 0), simulator_id("s", 2)), ("s".to_owned(), "s.2".to_owned()));
        assert_eq!([0.0, 64.0, 65.0, 130.0, 155.0, 180.0].map(fold_at), {
            use SimulatorFold::*;
            [Closed, Closed, Book, Book, Open, Open]
        });
        assert_eq!(upright_point(&SimulatorOrientation::LandscapeLeft, 0.25, 0.5), (0.5, 0.75));
        assert_eq!(upright_delta(&SimulatorOrientation::LandscapeLeft, 1.0, 2.0), (2.0, -1.0));
        assert!(is_udid("11111111-2222-3333-4444-555555555555") && is_udid("avd:Pixel_9") && !is_udid("all") && !is_udid("avd:-x"));
        assert!(is_android("avd:Pixel_9") && !is_android("11111111-2222-3333-4444-555555555555"));
    }
}
