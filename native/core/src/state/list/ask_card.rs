//! The card of a row (src/state/ask-card.ts): how long it waits before it goes to another row.

const TOWARD_CARD: f64 = 6.0;
const TOWARD_CARD_MS: u64 = 400;
const SWITCH_MS: u64 = 80;

/// The delay before the card moves to the row pointed at, in milliseconds: longer when the pointer, come to the list at
/// `entered_at`, has gone toward the card since (`switchDelay`).
pub fn switch_delay(entered_at: f64, x: f64) -> u64 {
    if x - entered_at >= TOWARD_CARD { TOWARD_CARD_MS } else { SWITCH_MS }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a pointer crossing the rows on its way to the card leaves the card time to be reached
    #[test]
    fn a_pointer_crossing_the_rows_on_its_way_to_the_card_leaves_the_card_time_to_be_reached() {
        assert_eq!(switch_delay(170.0, 210.0), 400);
        assert_eq!(switch_delay(170.0, 176.0), 400);
    }

    /// a pointer going down the list changes card at once
    #[test]
    fn a_pointer_going_down_the_list_changes_card_at_once() {
        assert_eq!((switch_delay(170.0, 170.0), switch_delay(170.0, 150.0), switch_delay(170.0, 175.0)), (80, 80, 80));
    }
}
