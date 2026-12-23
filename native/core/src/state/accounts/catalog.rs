//! The agents the add dialog and the onboarding offer: the built-in ones, then the catalog's (agent-catalog.ts).

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::protocol::{AddedAgent, Preferences, WorkerCli, WorkerSignIn};
use crate::rules::providers::{BUILT_IN_CLIS, added_agent, is_built_in, provider_info};
use crate::rules::search::{fold, fold_query};

#[derive(Debug, Clone, Deserialize)]
pub struct Install {
    pub unix: String,
    pub windows: Option<String>,
}

/// An agent of the ACP registry Atrium knows how to start, once its program is on this computer.
#[derive(Debug, Clone, Deserialize)]
pub struct CatalogAgent {
    pub id: String,
    pub name: String,
    pub command: String,
    pub site: String,
    pub install: Option<Install>,
    /// whether public/agents holds its logo
    #[serde(default)]
    pub logo: bool,
}

/// The agents of shared/agent-catalog-data.ts, read from that file so that there is one copy of them: one a line.
pub fn catalog() -> &'static [CatalogAgent] {
    static SHIPPED: LazyLock<Vec<CatalogAgent>> = LazyLock::new(|| {
        let source = include_str!("../../../../../shared/agent-catalog-data.ts");
        source.lines().filter_map(|line| serde_json::from_str(line.trim().trim_end_matches(',')).ok()).filter(|agent: &CatalogAgent| !agent.id.is_empty()).collect()
    });
    &SHIPPED
}

pub fn catalog_agent(cli: &str) -> Option<&'static CatalogAgent> {
    let id = cli.strip_prefix("acp-")?;
    catalog().iter().find(|agent| agent.id == id)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OfferState {
    Added,
    /// its program is on this computer, not added yet
    Here,
    Missing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgentOffer {
    pub cli: WorkerCli,
    pub name: String,
    pub state: OfferState,
}

fn added(preferences: &Preferences) -> &[AddedAgent] {
    preferences.agents.as_deref().unwrap_or_default()
}

/// `found`: the ids of the catalog's agents whose program is on this computer.
pub fn offer_state(cli: &str, preferences: &Preferences, status: &BTreeMap<String, WorkerSignIn>, found: &[String]) -> OfferState {
    let here = |state| if state { OfferState::Here } else { OfferState::Missing };
    if is_built_in(cli) {
        return if status.contains_key(cli) { OfferState::Added } else { OfferState::Missing };
    }
    if added_agent(added(preferences), cli).is_some() {
        return OfferState::Added;
    }
    here(cli.strip_prefix("acp-").is_some_and(|id| found.iter().any(|each| each == id)))
}

/// Every agent on offer, those whose program is here first: nothing to install for them.
pub fn agent_offers(preferences: &Preferences, status: &BTreeMap<String, WorkerSignIn>, found: &[String], query: &str) -> Vec<AgentOffer> {
    let built_in = BUILT_IN_CLIS.iter().filter_map(|&cli| Some((cli.to_owned(), provider_info(cli)?.name.to_owned())));
    let listed = catalog().iter().map(|agent| (format!("acp-{}", agent.id), agent.name.clone()));
    let wanted = fold_query(query);
    let mut offers: Vec<AgentOffer> = built_in
        .chain(listed)
        .filter(|(_, name)| fold(name).folded.contains(&wanted))
        .map(|(cli, name)| AgentOffer { state: offer_state(&cli, preferences, status, found), cli, name })
        .collect();
    offers.sort_by_key(|offer| offer.state != OfferState::Here);
    offers
}

/// What the grid shows before a search or « See all »: a few agents not in the list yet, those installed first.
pub const FEW_AGENTS: usize = 6;

pub fn few_offers(preferences: &Preferences, status: &BTreeMap<String, WorkerSignIn>, found: &[String]) -> Vec<AgentOffer> {
    agent_offers(preferences, status, found, "").into_iter().filter(|offer| offer.state != OfferState::Added).take(FEW_AGENTS).collect()
}

/// The settings to change for one more agent, or the same one with another command.
pub fn with_agent(preferences: &Preferences, id: &str, name: &str, command: &str) -> Preferences {
    let mut agents: Vec<AddedAgent> = added(preferences).iter().filter(|each| each.id != id).cloned().collect();
    agents.push(AddedAgent { id: id.to_owned(), name: name.to_owned(), command: Some(command.to_owned().into()), on: true, model: String::new() });
    Preferences { agents: Some(agents), ..Preferences::default() }
}

/// The settings to change to drop an agent; new sessions go back to Claude when they started on it.
pub fn without_agent(preferences: &Preferences, cli: &str) -> Preferences {
    let agents = added(preferences).iter().filter(|each| each.id != cli).cloned().collect();
    let default_provider = (preferences.default_provider.as_deref() == Some(cli)).then(|| "claude".to_owned());
    Preferences { agents: Some(agents), default_provider, ..Preferences::default() }
}

/// An id for a command of the user's own, free in their list.
pub fn own_agent_id(preferences: &Preferences) -> WorkerCli {
    let free = |id: &String| added_agent(added(preferences), id).is_none();
    (1..).map(|count| format!("acp-own-{count}")).find(free).unwrap_or_default()
}
