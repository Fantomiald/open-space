//! `agentLabel` and `setAddedAgents` of server/workers/registry.ts: what an agent is called in the words of the server.

use std::cell::RefCell;

use shared::accounts::providers::provider_name;
use shared::types::AddedAgent;

use crate::i18n::st;

thread_local! {
    /// of the server's one thread, so that each test has its own
    static ADDED: RefCell<Vec<AddedAgent>> = const { RefCell::new(Vec::new()) };
}

/// The agents the user added, whose names are used by every label.
pub fn set_added_agents(agents: Vec<AddedAgent>) {
    ADDED.with_borrow_mut(|added| *added = agents);
}

/// What an agent (or "claude") is called.
pub fn agent_label(cli: &str) -> String {
    ADDED.with_borrow(|added| provider_name(cli, added, st().workers.custom_agent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_an_added_agent_as_its_owner_did() {
        assert_eq!([agent_label("claude"), agent_label("codex")], ["Claude", "Codex"]);
        assert_eq!(agent_label("custom"), st().workers.custom_agent);
        set_added_agents(vec![AddedAgent { id: "custom".into(), name: "Fake agent".into(), command: None, on: true, model: String::new() }]);
        assert_eq!(agent_label("custom"), "Fake agent");
        set_added_agents(Vec::new());
        assert_eq!(agent_label("custom"), st().workers.custom_agent);
    }
}
