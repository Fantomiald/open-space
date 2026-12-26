//! The cards of what a session finished, made again (`src/state/result-versions.ts`).

use std::collections::HashMap;

/// Which card of its title this is, from the same agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultVersion {
    /// from 1
    pub version: usize,
    /// a later one took its place: it is folded
    pub replaced: bool,
}

/// Numbers the cards of the same title from the same agent, in any case: the last one stays open, those before it are
/// replaced. `subjects` says for each card, in order, what it is a card of.
pub fn result_versions<'a>(subjects: impl IntoIterator<Item = &'a str>) -> Vec<ResultVersion> {
    let mut versions: Vec<ResultVersion> = vec![];
    let mut last: HashMap<String, usize> = HashMap::new();
    for subject in subjects {
        let before = last.insert(subject.to_lowercase(), versions.len()).map(|at| &mut versions[at]);
        let version = before.map_or(1, |before| {
            before.replaced = true;
            before.version + 1
        });
        versions.push(ResultVersion { version, replaced: false });
    }
    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_made_again_replaces_the_one_before() {
        let versions = result_versions(["Export button", "Login", "EXPORT BUTTON", "export button"]);
        assert_eq!(versions.iter().map(|card| (card.version, card.replaced)).collect::<Vec<_>>(), [(1, true), (1, false), (2, true), (3, false)]);
        assert!(result_versions([]).is_empty());
    }
}
