//! shared/places.ts: how many sessions may be alive at once.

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
