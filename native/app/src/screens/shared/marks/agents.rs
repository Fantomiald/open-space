//! The agent and model fields shared by triggers and pipelines.

use rune::{El, Tx};
use snowkite_core::protocol::{Preferences, WorkerCli, WorkerModel};
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::store::Store;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::words::t;

use crate::kit::{Opt, select};
use crate::theme::Theme;

/// The agents found, signed in and on, plus the one a saved trigger or pipeline names even when it is gone or off.
pub fn agent_choices(store: &Store, machine: Option<&str>, chosen: Option<&str>) -> Vec<WorkerCli> {
    let home = store.home(machine);
    let fallback = Preferences::default();
    let preferences = home.preferences.as_deref().unwrap_or(&fallback);
    agent_clis(preferences.agents.as_deref().unwrap_or_default())
        .into_iter()
        .filter(|cli| (home.worker_status.contains_key(cli) && agent_on(cli, preferences)) || chosen == Some(cli.as_str()))
        .collect()
}

/// Whether a trigger or pipeline agent has any other agent to work on than Claude Code.
pub fn offers_agents(store: &Store, machine: Option<&str>, chosen: Option<&str>) -> bool {
    !agent_choices(store, machine, chosen).is_empty()
}

/// The models an agent listed, empty when its model is a name typed by the user.
pub fn agent_models(store: &Store, machine: Option<&str>, provider: &str) -> Vec<WorkerModel> {
    store.home(machine).worker_details.get(provider).map_or_else(Vec::new, |details| details.models.clone())
}

/// Which agent runs work on: Claude (no saved value) or one of the agents found.
#[allow(clippy::too_many_arguments)]
pub fn agent_select<S: 'static>(
    key: &str,
    choices: &[WorkerCli],
    preferences: Option<&Preferences>,
    chosen: Option<&str>,
    open: bool,
    theme: &Theme,
    layer: &mut Vec<El>,
    on_open: impl Fn(&mut S, bool, &mut Tx) + 'static,
    on_choose: impl Fn(&mut S, Option<String>, &mut Tx) + 'static,
) -> El {
    let mut options = vec![Opt::new("claude", "Claude")];
    options.extend(choices.iter().map(|cli| Opt::new(cli.clone(), agent_name(cli, preferences))));
    select(key, t().composer.tune.provider, options, Some(chosen.unwrap_or("claude")), open)
        .on_open(on_open)
        .on_choose(move |state, id, tx| on_choose(state, (id != "claude").then(|| id.to_owned()), tx))
        .build(theme, layer)
}
