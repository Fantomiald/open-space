//! The agents as accounts of Settings > Accounts: the order they take over in at a usage limit, the default one, their
//! fullest usage window (agent-accounts.ts), and their name on the page (agent-name.ts).

use std::collections::BTreeMap;

use crate::protocol::{Preferences, WorkerCli, WorkerDetails, WorkerLimit, WorkerSignIn};
use crate::rules::providers::{Relay, provider_name};
use crate::words::t;

/// The fullest of an agent's usage windows, a window past its reset counting as empty.
pub fn worker_limit(details: Option<&WorkerDetails>, now: f64) -> Option<WorkerLimit> {
    let limits = super::windows::live_limits(&details?.limits, now);
    limits.into_iter().reduce(|most, limit| if limit.percent > most.percent { limit } else { most })
}

/// The order with `relay` swapped with the one `shown` just before (-1) or after (+1) it; unchanged at either end.
pub fn moved_relay(list: &[Relay], shown: &[Relay], relay: &str, by: isize) -> Vec<Relay> {
    let other = shown.iter().position(|each| each == relay).and_then(|at| shown.get(at.checked_add_signed(by)?));
    let swapped = |each: &Relay| match other {
        Some(other) if each == relay => other.clone(),
        Some(other) if each == other => relay.to_owned(),
        _ => each.clone(),
    };
    list.iter().map(swapped).collect()
}

/// The order with `relay` dropped just before or after `target`.
pub fn dropped_relay(list: &[Relay], relay: &str, target: &str, after: bool) -> Vec<Relay> {
    let mut rest: Vec<Relay> = list.iter().filter(|each| *each != relay).cloned().collect();
    // dropped on itself, the target is not among the others
    let Some(at) = rest.iter().position(|each| each == target) else { return list.to_vec() };
    rest.insert(at + usize::from(after), relay.to_owned());
    rest
}

/// The agent new sessions start on when it is the default and signed in, else none (they start on a Claude account).
pub fn agent_default(preferences: &Preferences, status: &BTreeMap<String, WorkerSignIn>) -> Option<WorkerCli> {
    let chosen = preferences.default_provider.as_deref().filter(|&chosen| chosen != "claude")?;
    (status.get(chosen) == Some(&WorkerSignIn::Ready)).then(|| chosen.to_owned())
}

/// An agent's name: an added one by the name it was given, else « Agent perso » in the page's language.
pub fn agent_name(cli: &str, preferences: &Preferences) -> String {
    provider_name(cli, preferences.agents.as_deref().unwrap_or_default(), t().common.accounts.agents.custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lands before or after it, and stays when dropped on itself or on one out of the order
    #[test]
    fn a_relay_dropped_on_another_lands_before_or_after_it() {
        let words = |all: &[&str]| all.iter().map(|&one| one.to_owned()).collect::<Vec<Relay>>();
        let order = words(&["claude", "codex", "gemini", "account:second"]);
        assert_eq!(dropped_relay(&order, "gemini", "codex", false), words(&["claude", "gemini", "codex", "account:second"]));
        assert_eq!(dropped_relay(&order, "codex", "account:second", true), words(&["claude", "gemini", "account:second", "codex"]));
        assert_eq!(dropped_relay(&order, "codex", "codex", true), order);
        assert_eq!(dropped_relay(&order, "codex", "kimi", true), order);
    }
}
