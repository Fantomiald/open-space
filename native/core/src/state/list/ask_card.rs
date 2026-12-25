//! The card of a row (src/state/ask-card.ts): how long it waits before it goes to another row. Part "Main: the card of
//! a session in the list" fills it.

/// The delay before the card moves to the row pointed at, in milliseconds: longer when the pointer, come to the list at
/// `entered_at`, has gone toward the card since (`switchDelay`).
pub fn switch_delay(entered_at: f64, x: f64) -> u64 {
    let _ = (entered_at, x);
    0
}
