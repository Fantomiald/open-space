//! What the tuning panel says, read from the state for each frame: the models, the efforts, the accounts and the agents.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

use snowkite_core::protocol::{AccountApi, AccountInfo, ApiProvider, Effort, ModelChoice, Preferences, WorkerDetails, WorkerOption, WorkerSignIn};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{Capability, agent_clis, provider_can};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::accounts::spend::amount_text;
use snowkite_core::state::accounts::windows::{limit_window_short, shortest_limit};
use snowkite_core::state::list::labels::models;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::words::t;

use super::Tuning;
use crate::Snowkite;

/// The settings before the server spoke.
static UNHEARD: LazyLock<Preferences> = LazyLock::new(Preferences::default);

/// A setting of an agent that is on or off: where it is in the options, and its two values.
pub(super) struct Toggle {
    pub at: usize,
    pub on: String,
    pub off: String,
}

/// One frame of the panel and of its button.
pub(super) struct Read<'a> {
    pub preferences: &'a Preferences,
    pub accounts: &'a [AccountInfo],
    pub own_account: Option<&'a AccountInfo>,
    pub default_account: String,
    /// the agent it runs on, none for Claude
    pub agent: Option<String>,
    pub agents: Vec<String>,
    pub status: &'a BTreeMap<String, WorkerSignIn>,
    pub details: &'a BTreeMap<String, WorkerDetails>,
    /// an agent that names its models has a list, another a field
    pub has_models: bool,
    /// what was chosen for the agent, here or in the settings
    pub agent_chosen: String,
    pub models: Vec<ModelChoice>,
    pub model: ModelChoice,
    pub effort: String,
    pub efforts: bool,
    pub options: Vec<WorkerOption>,
    pub agent_effort: Option<usize>,
    pub toggles: Vec<Toggle>,
    /// more than one account or agent to choose from
    pub several: bool,
    pub fast: bool,
    pub ultracode: bool,
    pub now: f64,
}

impl Read<'_> {
    pub fn current(&self, tuning: &Tuning, option: &WorkerOption) -> String {
        option_current(option, tuning.chosen.get(&option.id).map(String::as_str), tuning.agent_options.is_some())
    }

    /// The account its button shows: one among several, for a session on Claude.
    pub fn account_shown(&self) -> Option<&AccountInfo> {
        self.own_account.filter(|_| self.agent.is_none() && self.accounts.len() > 1)
    }

    pub fn level(&self, tuning: &Tuning) -> String {
        self.agent_effort.map(|at| self.current(tuning, &self.options[at])).unwrap_or_default()
    }

    pub fn agent_fast(&self, tuning: &Tuning) -> bool {
        self.toggles.iter().any(|toggle| is_speed_option(&self.options[toggle.at]) && self.current(tuning, &self.options[toggle.at]) == toggle.on)
    }

    /// The model as the button says it, an agent's with the agent's name.
    pub fn model_label(&self) -> String {
        let Some(agent) = &self.agent else { return short_model_name(&self.model) };
        let mut words = vec![agent_name(agent, self.preferences)];
        if !self.model.value.is_empty() {
            words.push(self.model.label.clone());
        }
        words.join(" · ")
    }

    /// All that was chosen, in one line.
    pub fn summary(&self, tuning: &Tuning) -> String {
        let words = &t().composer.tune;
        let who = tuning.who();
        let mut said: Vec<String> = self.account_shown().map(account_name).into_iter().collect();
        said.push(self.model_label());
        if self.efforts {
            said.push(effort_name(&self.effort, false));
        }
        said.push(self.level(tuning));
        said.push(mode_name(tuning).to_lowercase());
        said.extend(self.agent_fast(tuning).then(|| words.fast.to_owned()));
        said.extend((tuning.ultracode && provider_can(who, Capability::Ultracode)).then(|| words.ultracode.to_owned()));
        said.extend((tuning.fast_mode && provider_can(who, Capability::FastMode)).then(|| words.fast.to_owned()));
        said.retain(|word| !word.is_empty());
        said.join(" · ")
    }

    pub fn ready(&self, cli: &str) -> bool {
        self.status.get(cli) == Some(&WorkerSignIn::Ready)
    }
}

pub(super) fn mode_name(tuning: &Tuning) -> String {
    let mode = tuning.permission_mode.as_str();
    t().composer.tune.modes.get(mode).unwrap_or(mode).to_owned()
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

pub(super) fn read<'a>(app: &'a Snowkite, tuning: &Tuning) -> Read<'a> {
    let store = &app.state.store;
    let machine = tuning.machine.as_deref();
    let home = store.home(machine);
    let own_preferences = store.preferences().unwrap_or(&UNHEARD);
    let preferences = home.preferences.as_deref().unwrap_or(own_preferences);
    let accounts: &[AccountInfo] = if machine.is_none() { app.state.accounts.accounts() } else { &[] };
    let own_account = tuning.account.as_ref().and_then(|own| accounts.iter().find(|account| account.id == own.id));
    let who = tuning.who();
    let agent = who.filter(|who| *who != "claude").map(str::to_owned);
    let agents: Vec<String> = if tuning.provider.is_some() {
        let listed = agent_clis(preferences.agents.as_deref().unwrap_or_default()).into_iter();
        listed.filter(|cli| (home.worker_status.contains_key(cli) && agent_on(cli, preferences)) || Some(cli) == agent.as_ref()).collect()
    } else {
        vec![]
    };
    let details = agent.as_ref().and_then(|cli| home.worker_details.get(cli));
    let agent_models = details.map(|details| details.models.as_slice()).unwrap_or_default();

    let agent_chosen = match &agent {
        Some(cli) if tuning.model.is_empty() => agent_model(cli, preferences),
        _ => tuning.model.clone(),
    };
    let chosen = if agent.is_none() {
        if tuning.model.is_empty() { "default".to_owned() } else { tuning.model.clone() }
    } else if agent_chosen.is_empty() && agent_models.iter().any(|model| model.id == tuning.active_model) {
        tuning.active_model.clone()
    } else {
        agent_chosen.clone()
    };
    let own_models = own_account.filter(|_| agent.is_none()).and_then(|account| account.api.as_ref()).filter(|api| !runs_claude(Some(api))).map(key_models);
    let keyed = own_models.is_some();
    let named = |value: &str, label: &str| ModelChoice { value: value.to_owned(), label: label.to_owned(), ..Default::default() };
    let choices = if agent.is_some() {
        let first = named("", t().composer.tune.agent_default);
        std::iter::once(first).chain(agent_models.iter().map(|model| named(&model.id, &model.name))).collect()
    } else if let Some(own_models) = own_models {
        own_models
    } else if home.models.is_empty() {
        fallback_models()
    } else {
        home.models.clone()
    };
    let models = retain_unknown(choices, &chosen);
    let model = models.iter().find(|choice| choice.value == chosen).cloned().unwrap_or_default();

    let options = if agent.is_some() { tuning.agent_options.clone().or_else(|| details.and_then(|details| details.options.clone())).unwrap_or_default() } else { vec![] };
    let agent_effort = options.iter().position(is_effort_option);
    let toggle = |(at, option)| switch_of(option).filter(|_| Some(at) != agent_effort).map(|(off, on)| Toggle { at, on, off });
    let toggles = options.iter().enumerate().filter_map(toggle).collect();
    // Claude Code names ultracode in /effort's hint only when it is offered
    let hint = store.commands_in(Some(&tuning.cwd), machine).iter().find(|command| command.name == "effort").and_then(|command| command.argument_hint.as_deref());
    let effort = tuning.effort.as_ref().filter(|effort| model.efforts.contains(effort)).map(|effort| effort.as_str().to_owned()).unwrap_or_default();
    Read {
        default_account: own_preferences.default_account.clone().filter(|id| accounts.iter().any(|account| account.id == *id)).unwrap_or_default(),
        several: tuning.account.is_some() && accounts.len() + agents.len() > 1,
        // kept in sight while on, so that it can be turned off on a model that does not take it
        fast: provider_can(who, Capability::FastMode) && (tuning.fast_mode || (!keyed && (home.models.is_empty() || model.fast == Some(true)))),
        ultracode: provider_can(who, Capability::Ultracode) && (tuning.ultracode || hint.is_none_or(|hint| hint.contains("ultracode"))),
        efforts: provider_can(who, Capability::Effort) && !model.efforts.is_empty(),
        has_models: !agent_models.is_empty(),
        status: &home.worker_status,
        details: &home.worker_details,
        now: now(),
        preferences,
        accounts,
        own_account,
        agent,
        agents,
        agent_chosen,
        models,
        model,
        effort,
        options,
        agent_effort,
        toggles,
    }
}

pub(super) fn all_efforts() -> Vec<Effort> {
    ["low", "medium", "high", "xhigh", "max"].into_iter().map(Effort::from).collect()
}

pub(super) fn fallback_models() -> Vec<ModelChoice> {
    models()
        .into_iter()
        .map(|(value, label)| ModelChoice {
            value: if value.is_empty() { "default".into() } else { value.into() },
            label: label.into(),
            efforts: all_efforts(),
            ..Default::default()
        })
        .collect()
}

pub(super) fn runs_claude(api: Option<&AccountApi>) -> bool {
    api.is_none_or(|api| matches!(&api.provider, ApiProvider::Anthropic | ApiProvider::Bedrock))
}

pub(super) fn key_models(api: &AccountApi) -> Vec<ModelChoice> {
    let mut seen = Vec::new();
    let mut choices = Vec::new();
    for (alias, name) in [("opus", &api.models.opus), ("sonnet", &api.models.sonnet), ("haiku", &api.models.haiku)] {
        if name.is_empty() || seen.contains(name) {
            continue;
        }
        seen.push(name.clone());
        choices.push(ModelChoice { value: alias.into(), label: name.clone(), efforts: all_efforts(), ..Default::default() });
    }
    choices
}

pub(super) fn retain_unknown(mut choices: Vec<ModelChoice>, chosen: &str) -> Vec<ModelChoice> {
    if !choices.iter().any(|choice| choice.value == chosen) {
        choices.push(ModelChoice { value: chosen.into(), label: chosen.into(), efforts: all_efforts(), ..Default::default() });
    }
    choices
}

pub(super) fn short_model_name(choice: &ModelChoice) -> String {
    if choice.value == "default" {
        return t().session.models.default.to_owned();
    }
    let Some(body) = choice.label.strip_suffix(')') else { return choice.label.clone() };
    let Some(open) = body.find('(') else { return choice.label.clone() };
    let start = body[..open].trim_end_matches(js::is_space).len();
    choice.label[..start].to_owned()
}

pub(super) fn model_hint(choice: &ModelChoice) -> String {
    let words = &t().composer.tune;
    if choice.value == "default" {
        return choice.description.as_deref().unwrap_or("").split(" · ").next().unwrap_or("").to_owned();
    }
    let name = format!("{} {}", choice.value, choice.label).to_lowercase();
    for family in ["fable", "opus", "sonnet", "haiku"] {
        if name.contains(family) {
            return words.model_hints.get(family).unwrap_or("").to_owned();
        }
    }
    choice.description.clone().unwrap_or_default()
}

pub(super) fn agent_model(cli: &str, preferences: &Preferences) -> String {
    match cli {
        "codex" => preferences.codex_model.clone().unwrap_or_default(),
        "gemini" => preferences.gemini_model.clone().unwrap_or_default(),
        "kimi" => preferences.kimi_model.clone().unwrap_or_default(),
        "opencode" => preferences.opencode_model.clone().unwrap_or_default(),
        _ => preferences.agents.as_deref().unwrap_or_default().iter().find(|agent| agent.id == cli).map(|agent| agent.model.clone()).unwrap_or_default(),
    }
}

pub(super) fn option_current(option: &WorkerOption, chosen: Option<&str>, session_options: bool) -> String {
    if !session_options
        && let Some(chosen) = chosen
        && option.values.iter().any(|value| value.id == chosen)
    {
        return chosen.to_owned();
    }
    option.current.clone()
}

pub(super) fn is_effort_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("thought_level")
}

pub(super) fn is_speed_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("speed")
}

pub(super) fn switch_of(option: &WorkerOption) -> Option<(String, String)> {
    if option.values.len() != 2 {
        return None;
    }
    const OFF: [&str; 8] = ["off", "false", "none", "disabled", "no", "standard", "default", "normal"];
    let off = option.values.iter().position(|value| OFF.contains(&value.id.to_lowercase().as_str()))?;
    let on = (0..option.values.len()).find(|index| *index != off)?;
    Some((option.values[off].id.clone(), option.values[on].id.clone()))
}

pub(super) fn inline_option(option: &WorkerOption) -> bool {
    option.values.len() <= 6 && option.values.iter().all(|value| js::len(&value.name) <= 9)
}

pub(super) fn level_name(id: &str) -> String {
    if ["low", "medium", "high", "xhigh", "max"].contains(&id) { t().composer.tune.effort_steps.get(id).unwrap_or(id).to_owned() } else { id.to_owned() }
}

pub(super) fn effort_name(id: &str, step: bool) -> String {
    if id.is_empty() {
        return t().composer.tune.default_effort.to_owned();
    }
    let words = &t().composer.tune;
    if step { words.effort_steps.get(id) } else { words.efforts.get(id) }.unwrap_or(id).to_owned()
}

pub(super) fn account_name(account: &AccountInfo) -> String {
    if account.name.is_empty() { t().common.accounts.main.to_owned() } else { account.name.clone() }
}

pub(super) fn account_moved(account: &AccountInfo) -> bool {
    account.claude.logged_in
        && match (&account.claude.email, &account.pinned_email) {
            (Some(email), Some(pinned)) => !email.is_empty() && !pinned.is_empty() && email.to_lowercase() != pinned.to_lowercase(),
            _ => false,
        }
}

pub(super) fn ordered_accounts<'a>(accounts: &'a [AccountInfo], default_id: &str) -> Vec<&'a AccountInfo> {
    let mut ordered: Vec<_> = accounts.iter().collect();
    ordered.sort_by_key(|account| if account.id == default_id { 0 } else { 1 });
    ordered
}

pub(super) fn account_matches(account: &AccountInfo, query: &str) -> bool {
    let wanted = query.trim().to_lowercase();
    wanted.is_empty()
        || [account_name(account), account.claude.email.clone().unwrap_or_default(), account.claude.plan.clone().unwrap_or_default()]
            .iter()
            .any(|text| text.to_lowercase().contains(&wanted))
}

pub(super) fn account_allowed(account: &AccountInfo, own: Option<&AccountInfo>, started: bool, current_id: &str) -> bool {
    !started || account.id == current_id || runs_claude(account.api.as_ref()) == runs_claude(own.and_then(|account| account.api.as_ref()))
}

pub(super) fn reset_passed(resets_at: Option<f64>, now: f64) -> bool {
    resets_at.is_some_and(|at| if at < 1e12 { at * 1000.0 } else { at } <= now)
}

pub(super) fn rounded_percent(value: f64) -> f64 {
    js::round(value.clamp(0.0, 100.0))
}

/// The five-hour and longest other window, as the web account rows read them.
pub(super) fn usage_of(account: &AccountInfo, now: f64) -> Option<(Option<f64>, Option<f64>)> {
    let quota = account.quota.as_ref()?;
    let five = quota.five_hour.map(|value| rounded_percent(if reset_passed(quota.resets_at, now) { 0.0 } else { value * 100.0 }));
    let longer = quota
        .windows
        .iter()
        .filter(|window| window.name != "five_hour")
        .map(|window| if reset_passed(window.resets_at, now) { 0.0 } else { window.utilization * 100.0 })
        .reduce(f64::max);
    if five.is_none() && longer.is_none() {
        return None;
    }
    Some((five, longer.map(rounded_percent)))
}

pub(super) fn short_usage(account: &AccountInfo, now: f64) -> String {
    if account.api.is_some() {
        return amount_text(account);
    }
    let Some((five, week)) = usage_of(account, now) else { return String::new() };
    match five {
        Some(five) => format!("{} · {}", limit_window_short(300.0), (t().common.percent)(five)),
        None => (t().common.percent)(week.unwrap_or(0.0)),
    }
}

pub(super) fn agent_main_usage(details: Option<&WorkerDetails>, now: f64) -> String {
    let Some(limit) = details.and_then(|details| shortest_limit(&details.limits)) else { return String::new() };
    let percent = if limit.resets_at <= now { 0.0 } else { js::round(limit.percent) };
    format!("{} · {}", limit_window_short(limit.window_minutes), (t().common.percent)(percent))
}

pub(super) fn fast_note(reason: &str) -> String {
    let notes = &t().composer.tune.fast_blocked;
    notes.get(reason).unwrap_or(notes.unknown).to_owned()
}
