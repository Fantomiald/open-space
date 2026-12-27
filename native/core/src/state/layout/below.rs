//! What the end of the list hides (`src/state/below.ts`).

/// One hidden line of the list: why it waits for the user, how many sessions it stands for, whether they are rows of
/// sessions (not a count of their own).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HiddenRow<N> {
    pub need: Option<N>,
    pub count: usize,
    pub row: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Below<N> {
    pub need: Option<N>,
    pub count: usize,
}

/// How many wait for the user and the most urgent of them, else how many sessions. The list names the needs, ordered
/// from the most urgent.
pub fn below_of<N: Copy + Ord>(hidden: &[HiddenRow<N>]) -> Option<Below<N>> {
    let need = hidden.iter().filter_map(|each| each.need).min();
    let counted = hidden.iter().filter(|each| if need.is_some() { each.need.is_some() } else { each.row });
    let count = counted.map(|each| each.count).sum();
    (count > 0).then_some(Below { need, count })
}
