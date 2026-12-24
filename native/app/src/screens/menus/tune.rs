//! Model, effort, permission, account and tool choices.

use std::collections::BTreeMap;
use std::rc::Rc;

use atrium_core::help::format::capitalized;
use atrium_core::protocol::{
    AccountApi, AccountInfo, ApiProvider, ClientMessage, Effort, ModelChoice, PermissionMode, Preferences, Session, WorkerDetails, WorkerOption, WorkerOptionValue, WorkerSignIn,
};
use atrium_core::rules::js;
use atrium_core::rules::providers::{Capability, agent_clis, provider_can};
use atrium_core::state::accounts::agents::{agent_name, worker_limit};
use atrium_core::state::accounts::spend::{amount_text, uncounted_mark};
use atrium_core::state::accounts::windows::{limit_window_short, shortest_limit};
use atrium_core::state::desk::SettingsSection;
use atrium_core::state::list::labels::{mode_label, models};
use atrium_core::state::list::queue::agent_on;
use atrium_core::words::t;
use rune::{El, Tx};
use rune_kit::TextInput;

use super::{Choose, Item, MenuItems, context_menu, menu_under};
use crate::{Atrium, icons};

/// The localized tuning rows for an existing session. The session is read again for every frame.
pub fn menu_items(app: &Atrium, session_id: &str) -> MenuItems {
    let Some(session) = app.state.sessions().iter().find(|session| session.id == session_id) else {
        return MenuItems::new(t().composer.tune.title);
    };
    build_menu(app, session)
}

/// A context area which opens tuning for an existing session at the press point.
pub fn tune_context_menu(key: impl Into<String>, area: El, session_id: impl Into<String>) -> El {
    let session_id = session_id.into();
    context_menu(key, area, move |app| menu_items(app, &session_id))
}

/// A trigger which opens tuning for an existing session below it.
pub fn tune_menu_under(key: impl Into<String>, trigger: El, session_id: impl Into<String>) -> El {
    let session_id = session_id.into();
    menu_under(key, trigger, move |app| menu_items(app, &session_id))
}

#[derive(Clone, Default)]
struct TuneChange {
    model: Option<String>,
    effort: Option<Effort>,
    ultracode: Option<bool>,
    fast_mode: Option<bool>,
    permission_mode: Option<PermissionMode>,
    options: Option<BTreeMap<String, String>>,
}

fn tune_message(session_id: &str, change: TuneChange) -> ClientMessage {
    ClientMessage::Tune {
        session_id: session_id.to_owned(),
        model: change.model,
        effort: change.effort,
        ultracode: change.ultracode,
        fast_mode: change.fast_mode,
        permission_mode: change.permission_mode,
        options: change.options,
    }
}

fn account_message(session_id: &str, account: &str) -> ClientMessage {
    ClientMessage::SessionAccount { session_id: session_id.to_owned(), account: account.to_owned() }
}

fn provider_message(session_id: &str, to: &str) -> ClientMessage {
    ClientMessage::SwitchProvider { session_id: session_id.to_owned(), to: to.to_owned() }
}

fn send(app: &mut Atrium, tx: &mut Tx, message: ClientMessage) {
    app.act(tx, |desk| desk.send(&message));
    super::Menus::close_submenus(app, tx);
}

fn search_field(app: &Atrium, key: &str, label: &str) -> El {
    let edit_key = key.to_owned();
    TextInput::new(&app.menus.query_edit(key))
        .label(label)
        .placeholder(label)
        .on_edit_opt(move |app: &mut Atrium| app.menus.query_mut(&edit_key))
        .autofocus()
        .build(&super::kit(&app.look.theme))
        .key(key)
        .w_full()
}

fn input_field(app: &Atrium, key: &str, label: &str, placeholder: &str, commit: Choose) -> El {
    let edit_key = key.to_owned();
    let submit_key = key.to_owned();
    let blur_key = key.to_owned();
    let submit = commit.clone();
    let blur = commit.clone();
    TextInput::new(&app.menus.query_edit(key))
        .label(label)
        .placeholder(placeholder)
        .max_len(100)
        .on_edit_opt(move |app: &mut Atrium| app.menus.query_mut(&edit_key))
        .on_submit(move |app: &mut Atrium, tx: &mut Tx| super::Menus::commit_input(app, tx, &submit_key, submit.clone()))
        .on_blur(move |app: &mut Atrium, tx: &mut Tx| super::Menus::commit_input(app, tx, &blur_key, blur.clone()))
        .autofocus()
        .select_all_on_focus(true)
        .build(&super::kit(&app.look.theme))
        .key(key)
        .w_full()
}

fn message_row(label: impl Into<String>, key: impl Into<String>, message: ClientMessage) -> Item {
    Item::new(label).key(key).close_on_select(false).on_select(move |app: &mut Atrium, tx| send(app, tx, message.clone()))
}

fn all_efforts() -> Vec<Effort> {
    ["low", "medium", "high", "xhigh", "max"].into_iter().map(Effort::from).collect()
}

fn fallback_models() -> Vec<ModelChoice> {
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

fn runs_claude(api: Option<&AccountApi>) -> bool {
    api.is_none_or(|api| matches!(&api.provider, ApiProvider::Anthropic | ApiProvider::Bedrock))
}

fn key_models(api: &AccountApi) -> Vec<ModelChoice> {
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

fn retain_unknown(mut choices: Vec<ModelChoice>, chosen: &str) -> Vec<ModelChoice> {
    if !choices.iter().any(|choice| choice.value == chosen) {
        choices.push(ModelChoice { value: chosen.into(), label: chosen.into(), efforts: all_efforts(), ..Default::default() });
    }
    choices
}

fn short_model_name(choice: &ModelChoice) -> String {
    if choice.value == "default" {
        return t().session.models.default.to_owned();
    }
    let Some(body) = choice.label.strip_suffix(')') else { return choice.label.clone() };
    let Some(open) = body.find('(') else { return choice.label.clone() };
    let start = body[..open].trim_end_matches(js::is_space).len();
    choice.label[..start].to_owned()
}

fn model_hint(choice: &ModelChoice) -> String {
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

fn agent_model(cli: &str, preferences: &Preferences) -> String {
    match cli {
        "codex" => preferences.codex_model.clone().unwrap_or_default(),
        "gemini" => preferences.gemini_model.clone().unwrap_or_default(),
        "kimi" => preferences.kimi_model.clone().unwrap_or_default(),
        "opencode" => preferences.opencode_model.clone().unwrap_or_default(),
        _ => preferences.agents.as_deref().unwrap_or_default().iter().find(|agent| agent.id == cli).map(|agent| agent.model.clone()).unwrap_or_default(),
    }
}

fn option_current(option: &WorkerOption, chosen: Option<&str>, session_options: bool) -> String {
    if !session_options
        && let Some(chosen) = chosen
        && option.values.iter().any(|value| value.id == chosen)
    {
        return chosen.to_owned();
    }
    option.current.clone()
}

fn is_effort_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("thought_level")
}

fn is_speed_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("speed")
}

fn switch_of(option: &WorkerOption) -> Option<(String, String)> {
    if option.values.len() != 2 {
        return None;
    }
    const OFF: [&str; 8] = ["off", "false", "none", "disabled", "no", "standard", "default", "normal"];
    let off = option.values.iter().position(|value| OFF.contains(&value.id.to_lowercase().as_str()))?;
    let on = (0..option.values.len()).find(|index| *index != off)?;
    Some((option.values[off].id.clone(), option.values[on].id.clone()))
}

fn inline_option(option: &WorkerOption) -> bool {
    option.values.len() <= 6 && option.values.iter().all(|value| js::len(&value.name) <= 9)
}

fn level_name(id: &str) -> String {
    if ["low", "medium", "high", "xhigh", "max"].contains(&id) { t().composer.tune.effort_steps.get(id).unwrap_or(id).to_owned() } else { id.to_owned() }
}

fn effort_name(id: &str, step: bool) -> String {
    if id.is_empty() {
        return t().composer.tune.default_effort.to_owned();
    }
    let words = &t().composer.tune;
    if step { words.effort_steps.get(id) } else { words.efforts.get(id) }.unwrap_or(id).to_owned()
}

fn effort_row(session_id: &str, value: &str, checked: bool) -> Item {
    let message = tune_message(session_id, TuneChange { effort: Some(Effort::from(value)), ..Default::default() });
    message_row(effort_name(value, true), format!("effort-{}", if value.is_empty() { "default" } else { value }), message).radio(checked)
}

fn option_message(session_id: &str, option: &str, value: &str) -> ClientMessage {
    tune_message(session_id, TuneChange { options: Some(BTreeMap::from([(option.to_owned(), value.to_owned())])), ..Default::default() })
}

fn option_row(session_id: &str, option: &WorkerOption, value: &WorkerOptionValue, current: &str, label: String, inline: bool) -> Item {
    let checked = value.id == current;
    let mut row = Item::new(label).key(format!("option-{}-{}", option.id, value.id)).radio(checked).close_on_select(false);
    if let Some(description) = value.description.clone().filter(|description| !description.is_empty()) {
        row = if inline { row.help(description) } else { row.description(description) };
    }
    if !checked {
        let message = option_message(session_id, &option.id, &value.id);
        row = row.on_select(move |app: &mut Atrium, tx| send(app, tx, message.clone()));
    }
    row
}

fn account_name(account: &AccountInfo) -> String {
    if account.name.is_empty() { t().common.accounts.main.to_owned() } else { account.name.clone() }
}

fn account_moved(account: &AccountInfo) -> bool {
    account.claude.logged_in
        && match (&account.claude.email, &account.pinned_email) {
            (Some(email), Some(pinned)) => !email.is_empty() && !pinned.is_empty() && email.to_lowercase() != pinned.to_lowercase(),
            _ => false,
        }
}

fn ordered_accounts<'a>(accounts: &'a [AccountInfo], default_id: &str) -> Vec<&'a AccountInfo> {
    let mut ordered: Vec<_> = accounts.iter().collect();
    ordered.sort_by_key(|account| if account.id == default_id { 0 } else { 1 });
    ordered
}

fn account_matches(account: &AccountInfo, query: &str) -> bool {
    let wanted = query.trim().to_lowercase();
    wanted.is_empty()
        || [account_name(account), account.claude.email.clone().unwrap_or_default(), account.claude.plan.clone().unwrap_or_default()]
            .iter()
            .any(|text| text.to_lowercase().contains(&wanted))
}

fn account_allowed(account: &AccountInfo, own: Option<&AccountInfo>, started: bool, current_id: &str) -> bool {
    !started || account.id == current_id || runs_claude(account.api.as_ref()) == runs_claude(own.and_then(|account| account.api.as_ref()))
}

fn reset_passed(resets_at: Option<f64>, now: f64) -> bool {
    resets_at.is_some_and(|at| if at < 1e12 { at * 1000.0 } else { at } <= now)
}

fn rounded_percent(value: f64) -> f64 {
    js::round(value.clamp(0.0, 100.0))
}

/// The five-hour and longest other window, as the web account rows read them.
fn usage_of(account: &AccountInfo, now: f64) -> Option<(Option<f64>, Option<f64>)> {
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

fn short_usage(account: &AccountInfo, now: f64) -> String {
    if account.api.is_some() {
        return amount_text(account);
    }
    let Some((five, week)) = usage_of(account, now) else { return String::new() };
    match five {
        Some(five) => format!("{} · {}", limit_window_short(300.0), (t().common.percent)(five)),
        None => (t().common.percent)(week.unwrap_or(0.0)),
    }
}

fn account_usage(account: &AccountInfo, now: f64) -> String {
    if account.api.is_some() {
        return amount_text(account);
    }
    if !account.claude.logged_in {
        return t().common.accounts.signed_out.to_owned();
    }
    let Some((five, week)) = usage_of(account, now) else { return "-".into() };
    five.or(week).map_or_else(|| "-".into(), |level| (t().common.percent)(level))
}

fn agent_main_usage(details: Option<&WorkerDetails>, now: f64) -> String {
    let Some(limit) = details.and_then(|details| shortest_limit(&details.limits)) else { return String::new() };
    let percent = if limit.resets_at <= now { 0.0 } else { js::round(limit.percent) };
    format!("{} · {}", limit_window_short(limit.window_minutes), (t().common.percent)(percent))
}

fn agent_row_usage(details: Option<&WorkerDetails>, ready: bool, now: f64) -> String {
    if !ready {
        return t().common.accounts.signed_out.to_owned();
    }
    worker_limit(details, now).map_or_else(String::new, |limit| (t().common.percent)(js::round(limit.percent)))
}

fn fast_note(reason: &str) -> String {
    let notes = &t().composer.tune.fast_blocked;
    notes.get(reason).unwrap_or(notes.unknown).to_owned()
}

fn choose_account(app: &mut Atrium, tx: &mut Tx, session_id: &str, current_id: &str, id: &str, from_agent: bool) {
    if from_agent {
        send(app, tx, provider_message(session_id, "claude"));
    }
    if id != current_id {
        send(app, tx, account_message(session_id, id));
    }
}

fn provider_choice(session_id: &str, cli: &str, label: String, checked: bool, disabled: bool, blocked: Option<&str>) -> Item {
    let mut row = Item::new(label).key(format!("provider-{cli}")).radio(checked).disabled(disabled).close_on_select(false);
    if let Some(blocked) = blocked {
        row = row.help(blocked);
    }
    if !checked && !disabled {
        let message = provider_message(session_id, cli);
        row = row.on_select(move |app: &mut Atrium, tx| send(app, tx, message.clone()));
    }
    row
}

#[allow(clippy::too_many_arguments)]
fn agent_row(session_id: &str, cli: &str, name: String, details: Option<&WorkerDetails>, ready: bool, checked: bool, blocked: Option<&str>, now: f64) -> Item {
    let disabled = !ready || blocked.is_some();
    let mut row = Item::new(name.clone()).key(format!("agent-{cli}")).radio(checked).disabled(disabled).badge(agent_row_usage(details, ready, now)).close_on_select(false);
    let help = if let Some(blocked) = blocked {
        blocked.to_owned()
    } else if !ready {
        (t().composer.tune.provider_signed_out)(&name)
    } else if !checked {
        t().composer.tune.provider_switch.to_owned()
    } else {
        String::new()
    };
    if !help.is_empty() {
        row = row.help(help);
    }
    if !checked && !disabled {
        let message = provider_message(session_id, cli);
        row = row.on_select(move |app: &mut Atrium, tx| send(app, tx, message.clone()));
    }
    row
}

fn build_menu(app: &Atrium, session: &Session) -> MenuItems {
    let words = &t().composer.tune;
    let home = app.state.store.home(session.machine.as_deref());
    let fallback_preferences = Preferences::default();
    let preferences = home.preferences.as_deref().or_else(|| app.state.store.preferences()).unwrap_or(&fallback_preferences);
    let accounts: &[AccountInfo] = if session.machine.is_none() { app.state.accounts.accounts() } else { &[] };
    let current_account_id = session.account.as_deref().unwrap_or("");
    let own_account = accounts.iter().find(|account| account.id == current_account_id);
    let agent = session.provider.as_deref().filter(|provider| !provider.is_empty() && *provider != "claude");
    let agents: Vec<String> = agent_clis(preferences.agents.as_deref().unwrap_or_default())
        .into_iter()
        .filter(|cli| (home.worker_status.contains_key(cli) && agent_on(cli, preferences)) || Some(cli.as_str()) == agent)
        .collect();
    let details = agent.and_then(|cli| home.worker_details.get(cli));
    let agent_models = details.map(|details| details.models.as_slice()).unwrap_or(&[]);
    let setting_model = agent.map(|cli| agent_model(cli, preferences)).unwrap_or_default();
    let provider_model = agent.and_then(|cli| session.provider_models.as_ref().and_then(|models| models.get(cli))).cloned().unwrap_or_default();
    let agent_chosen = if provider_model.is_empty() { setting_model } else { provider_model };
    let agent_active = if agent.is_some() && agent_chosen.is_empty() && !session.active_model.is_empty() && agent_models.iter().any(|model| model.id == session.active_model) {
        session.active_model.clone()
    } else {
        String::new()
    };
    let chosen = if agent.is_some() {
        if agent_chosen.is_empty() { agent_active } else { agent_chosen }
    } else if session.model.is_empty() {
        "default".into()
    } else {
        session.model.clone()
    };
    let own_models = if agent.is_none() { own_account.and_then(|account| account.api.as_ref()).filter(|api| !runs_claude(Some(api))).map(key_models) } else { None };
    let choices = if agent.is_some() {
        let mut choices = vec![ModelChoice { value: String::new(), label: words.agent_default.into(), ..Default::default() }];
        choices.extend(agent_models.iter().map(|model| ModelChoice { value: model.id.clone(), label: model.name.clone(), ..Default::default() }));
        choices
    } else if let Some(own_models) = &own_models {
        own_models.clone()
    } else if !home.models.is_empty() {
        home.models.clone()
    } else {
        fallback_models()
    };
    let options = retain_unknown(choices, &chosen);
    let model = options.iter().find(|choice| choice.value == chosen).cloned().unwrap_or_else(|| ModelChoice {
        value: chosen.clone(),
        label: chosen.clone(),
        efforts: all_efforts(),
        ..Default::default()
    });
    let fast_offered = session.fast_mode || (own_models.is_none() && (home.models.is_empty() || model.fast == Some(true)));
    let effort_hint = app
        .state
        .store
        .commands_in(Some(&session.cwd), session.machine.as_deref())
        .iter()
        .find(|command| command.name == "effort")
        .and_then(|command| command.argument_hint.as_deref());
    let ultracode_offered = session.ultracode || effort_hint.is_none_or(|hint| hint.contains("ultracode"));
    let blocked = session.untrusted.then(|| words.provider_untrusted.to_owned());
    let now = app.menus.now();
    let several = session.machine.is_none() && accounts.len() + agents.len() > 1;
    let default_account =
        app.state.store.preferences().and_then(|preferences| preferences.default_account.as_deref()).filter(|id| accounts.iter().any(|account| account.id == *id)).unwrap_or("");
    let chosen_options = agent.and_then(|cli| session.provider_options.as_ref().and_then(|options| options.get(cli))).cloned().unwrap_or_default();
    let session_options = session.agent_options.is_some();
    let agent_options =
        if agent.is_some() { session.agent_options.clone().or_else(|| details.and_then(|details| details.options.clone())).unwrap_or_default() } else { Vec::new() };
    let current_of = |option: &WorkerOption| option_current(option, chosen_options.get(&option.id).map(String::as_str), session_options);
    let effort_index = agent_options.iter().position(is_effort_option);
    let switch_indexes: Vec<usize> =
        agent_options.iter().enumerate().filter(|(index, option)| Some(*index) != effort_index && switch_of(option).is_some()).map(|(index, _)| index).collect();
    let mut menu = MenuItems::new(words.title).min_width(240.0);

    if several && own_account.is_some() {
        let wanted = app.menus.query("account-search").trim().to_lowercase();
        let mut rows = vec![Item::custom(search_field(app, "account-search", words.find_account)).key("account-search")];
        for account in ordered_accounts(accounts, default_account) {
            if !account_matches(account, &wanted) {
                continue;
            }
            let id = account.id.clone();
            let checked = agent.is_none() && id == current_account_id;
            let allowed = account_allowed(account, own_account, session.resumable, current_account_id);
            let mut row = Item::new(account_name(account))
                .key(format!("account-{id}"))
                .radio(checked)
                .disabled(!account.claude.logged_in || !allowed)
                .badge(account_usage(account, now))
                .close_on_select(false);
            if let Some(email) = account.claude.email.clone() {
                row = row.help(email);
            }
            let mut marks = Vec::new();
            if account_moved(account) {
                marks.push(t().common.accounts.moved_short);
            }
            if let Some(mark) = uncounted_mark(account) {
                marks.push(mark);
            }
            if !marks.is_empty() {
                row = row.description(marks.join(" "));
            }
            let session_id = session.id.clone();
            let current_id = current_account_id.to_owned();
            let from_agent = agent.is_some();
            row = row.on_select(move |app: &mut Atrium, tx| choose_account(app, tx, &session_id, &current_id, &id, from_agent));
            rows.push(row);
        }
        for cli in &agents {
            if !agent_name(cli, preferences).to_lowercase().contains(&wanted) {
                continue;
            }
            let ready = home.worker_status.get(cli) == Some(&WorkerSignIn::Ready);
            rows.push(agent_row(&session.id, cli, agent_name(cli, preferences), home.worker_details.get(cli), ready, Some(cli.as_str()) == agent, blocked.as_deref(), now));
        }
        if rows.len() == 1 {
            rows.push(Item::new(words.no_account).key("no-account").aria_disabled(true));
        }
        rows.push(Item::new(t().common.accounts.add).key("add-account").icon(icons::plus()).on_select(|app: &mut Atrium, tx| {
            app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None));
        }));
        let label = agent.map(|cli| agent_name(cli, preferences)).or_else(|| own_account.map(account_name)).unwrap_or_default();
        let badge = if agent.is_some() { agent_main_usage(details, now) } else { own_account.map(|account| short_usage(account, now)).unwrap_or_default() };
        let mut item = Item::new(label).key("account").badge(badge).submenu(rows).on_submenu(|_: &mut Atrium, tx: &mut Tx| tx.focus_when_shown("account-search", false));
        if let Some(blocked) = &blocked {
            item = item.description(blocked.clone());
        }
        menu = menu.item(item);
    }

    if session.machine.is_some() && !agents.is_empty() {
        let mut rows = vec![provider_choice(&session.id, "claude", agent_name("claude", preferences), agent.is_none(), false, None)];
        for cli in &agents {
            let ready = home.worker_status.get(cli) == Some(&WorkerSignIn::Ready);
            rows.push(provider_choice(&session.id, cli, agent_name(cli, preferences), Some(cli.as_str()) == agent, !ready || blocked.is_some(), blocked.as_deref()));
        }
        let mut item = Item::new(words.runs_on).key("runs-on").submenu(rows);
        if let Some(blocked) = &blocked {
            item = item.description(blocked.clone());
        }
        menu = menu.item(item);
    }

    if agent.is_some() && agent_models.is_empty() {
        let session_id = session.id.clone();
        let commit: Choose = Rc::new(move |app: &mut Atrium, value: &str, tx: &mut Tx| {
            let message = tune_message(&session_id, TuneChange { model: Some(value.to_owned()), ..Default::default() });
            send(app, tx, message);
        });
        menu = menu.item(Item::input(input_field(app, "agent-model-input", words.model, words.agent_default, commit), chosen.clone()).key("agent-model-input"));
        if session.resumable {
            menu = menu.group_label(words.agent_model_next);
        }
    } else {
        let model_rows = options
            .iter()
            .map(|choice| {
                let value = choice.value.clone();
                let sent = if value == "default" { String::new() } else { value.clone() };
                let message = tune_message(&session.id, TuneChange { model: Some(sent), ..Default::default() });
                let mut row = message_row(short_model_name(choice), format!("model-{value}"), message).radio(value == chosen);
                let hint = model_hint(choice);
                if !hint.is_empty() {
                    row = row.description(hint);
                }
                row
            })
            .collect();
        let mut model_item = Item::new(short_model_name(&model)).key("model").submenu(model_rows);
        if agent.is_some() {
            if session.resumable {
                model_item = model_item.description(words.agent_model_next);
            }
        } else {
            let hint = model_hint(&model);
            if !hint.is_empty() {
                model_item = model_item.badge(hint);
            }
        }
        menu = menu.item(model_item);
    }

    if agent.is_none() && provider_can(session.provider.as_deref(), Capability::Effort) && !model.efforts.is_empty() {
        let current = session.effort.as_ref().filter(|effort| model.efforts.contains(effort)).cloned().unwrap_or_default();
        let mut rows = vec![effort_row(&session.id, "", current.as_str().is_empty())];
        for effort in &model.efforts {
            rows.push(effort_row(&session.id, effort.as_str(), current == *effort));
        }
        menu = menu.item(Item::new(words.effort).key("effort").badge(effort_name(current.as_str(), false)).submenu(rows));
    }

    if let Some(index) = effort_index {
        let option = &agent_options[index];
        let current = current_of(option);
        let rows = option.values.iter().map(|value| option_row(&session.id, option, value, &current, level_name(&value.id), false)).collect();
        menu = menu.item(Item::new(words.effort).key("agent-effort").badge(level_name(&current)).submenu(rows));
    }

    for (index, option) in agent_options.iter().enumerate() {
        if Some(index) == effort_index || switch_indexes.contains(&index) {
            continue;
        }
        let current = current_of(option);
        if inline_option(option) {
            menu = menu.group_label(option.name.clone());
            for value in &option.values {
                menu = menu.item(option_row(&session.id, option, value, &current, value.name.clone(), true));
            }
        } else {
            let rows = option.values.iter().map(|value| option_row(&session.id, option, value, &current, value.name.clone(), false)).collect();
            let current_name = option.values.iter().find(|value| value.id == current).map(|value| value.name.clone()).unwrap_or_else(|| current.clone());
            menu = menu.item(Item::new(option.name.clone()).key(format!("option-{}", option.id)).badge(current_name).submenu(rows));
        }
    }

    let mut permission_rows = Vec::new();
    for mode in [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan] {
        let label = words.modes.get(mode.as_str()).unwrap_or(mode.as_str()).to_owned();
        let message = tune_message(&session.id, TuneChange { permission_mode: Some(mode.clone()), ..Default::default() });
        permission_rows.push(message_row(label, format!("permission-{}", mode.as_str()), message).radio(session.permission_mode == mode).help(mode_label(mode, false)));
    }
    menu = menu.item(Item::new(words.permissions).key("permissions").submenu(permission_rows));

    for index in switch_indexes {
        let option = &agent_options[index];
        let Some((off, on)) = switch_of(option) else { continue };
        let current = current_of(option);
        let checked = current == on;
        let target = if checked { off } else { on };
        let label = if is_speed_option(option) { capitalized(words.fast) } else { option.name.clone() };
        let mut row = Item::new(label).key(format!("switch-{}", option.id)).checked(checked).close_on_select(false);
        if target != current {
            let message = option_message(&session.id, &option.id, &target);
            row = row.on_select(move |app: &mut Atrium, tx| send(app, tx, message.clone()));
        }
        menu = menu.item(row);
    }

    if provider_can(session.provider.as_deref(), Capability::FastMode) && fast_offered {
        let message = tune_message(&session.id, TuneChange { fast_mode: Some(!session.fast_mode), ..Default::default() });
        let mut row = message_row(capitalized(words.fast), "fast", message).checked(session.fast_mode);
        if session.fast_mode
            && let Some(reason) = session.fast_mode_blocked.as_deref()
        {
            row = row.description(fast_note(reason));
        }
        menu = menu.item(row);
    }
    if provider_can(session.provider.as_deref(), Capability::Ultracode) && ultracode_offered {
        let message = tune_message(&session.id, TuneChange { ultracode: Some(!session.ultracode), ..Default::default() });
        menu = menu.item(message_row(words.ultracode, "ultracode", message).checked(session.ultracode));
    }
    menu
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::*;
    use atrium_core::net::link::{News, Outbox};
    use atrium_core::protocol;
    use atrium_core::protocol::{AccountApi, AccountInfo, ApiProvider, ClaudeAccount, ModelChoice, WorkerOption, WorkerOptionValue};
    use futures::channel::mpsc::unbounded;
    use rune::{Cx, El, Env, Key, KeyEvent, Mods, Runtime, el};
    use serde_json::{Value, json};

    use crate::screens::menus::{Action, Entry};

    fn option(id: &str, current: &str, values: &[&str]) -> WorkerOption {
        WorkerOption {
            id: id.into(),
            name: id.into(),
            current: current.into(),
            values: values.iter().map(|value| WorkerOptionValue { id: (*value).into(), name: (*value).into(), description: None }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn keeps_an_unknown_current_model() {
        let choices = vec![ModelChoice { value: "opus".into(), label: "Opus".into(), ..Default::default() }];
        let kept = retain_unknown(choices, "claude-private-full-name");
        assert_eq!(kept.iter().map(|choice| choice.value.as_str()).collect::<Vec<_>>(), ["opus", "claude-private-full-name"]);
        assert_eq!(retain_unknown(kept, "opus").len(), 2);
    }

    #[test]
    fn short_model_names_drop_only_a_trailing_parenthetical() {
        let choice = |label: &str| ModelChoice { value: "model".into(), label: label.into(), ..Default::default() };
        assert_eq!(short_model_name(&choice("Opus (latest)")), "Opus");
        assert_eq!(short_model_name(&choice("Opus(latest)")), "Opus");
        assert_eq!(short_model_name(&choice("Opus (latest) ")), "Opus (latest) ");
        assert_eq!(short_model_name(&choice("Opus (latest")), "Opus (latest");
    }

    #[test]
    fn agent_option_overrides_only_take_offered_values() {
        let option = option("mode", "standard", &["standard", "fast"]);
        assert_eq!(option_current(&option, Some("fast"), false), "fast");
        assert_eq!(option_current(&option, Some("missing"), false), "standard");
        assert_eq!(option_current(&option, Some("fast"), true), "standard");
    }

    #[test]
    fn recognizes_only_two_value_off_on_switches() {
        assert_eq!(switch_of(&option("speed", "off", &["off", "fast"])), Some(("off".into(), "fast".into())));
        assert_eq!(switch_of(&option("speed", "off", &["off", "on", "fast"])), None);
        assert_eq!(switch_of(&option("speed", "low", &["low", "high"])), None);
    }

    #[test]
    fn accounts_are_default_first_searchable_and_ready() {
        let mut main = AccountInfo { id: "".into(), name: "".into(), claude: ClaudeAccount { logged_in: true, ..Default::default() }, ..Default::default() };
        main.claude.email = Some("main@example.test".into());
        let other = AccountInfo {
            id: "other".into(),
            name: "Other".into(),
            claude: ClaudeAccount { logged_in: false, ..Default::default() },
            api: Some(AccountApi { provider: ApiProvider::Custom, ..Default::default() }),
            ..Default::default()
        };
        let accounts = vec![other, main];
        let ordered = ordered_accounts(&accounts, "");
        assert_eq!(ordered.iter().map(|account| account.id.as_str()).collect::<Vec<_>>(), ["", "other"]);
        assert!(account_matches(ordered[0], "MAIN@EXAMPLE"));
        assert!(!account_allowed(&accounts[1], Some(&accounts[0]), true, "other"));
    }

    #[test]
    fn existing_session_messages_keep_the_web_shapes() {
        assert_eq!(
            serde_json::to_value(tune_message("s", TuneChange { model: Some(String::new()), ..Default::default() })).unwrap(),
            json!({"t":"tune","sessionId":"s","model":""})
        );
        assert_eq!(serde_json::to_value(account_message("s", "a")).unwrap(), json!({"t":"sessionAccount","sessionId":"s","account":"a"}));
        assert_eq!(serde_json::to_value(provider_message("s", "codex")).unwrap(), json!({"t":"switchProvider","sessionId":"s","to":"codex"}));
    }

    fn context_body(_: &Atrium, _: &mut Cx<Atrium>) -> El {
        tune_context_menu("context", el().key("area").w_full().h_full(), "a")
    }

    fn under_body(_: &Atrium, _: &mut Cx<Atrium>) -> El {
        tune_menu_under("under", el().w_full().h_full(), "a")
    }

    fn context_view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        crate::frame(context_body, app, cx)
    }

    fn under_view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
        crate::frame(under_body, app, cx)
    }

    fn window(view: fn(&Atrium, &mut Cx<Atrium>) -> El) -> (Runtime<Atrium>, Receiver<String>) {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = Runtime::new(Atrium::new(outbox, news, None, None), view, (500.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        (rt, sent)
    }

    fn frame(rt: &mut Runtime<Atrium>) {
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
    }

    fn key(rt: &mut Runtime<Atrium>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        frame(rt);
    }

    fn open(rt: &mut Runtime<Atrium>) {
        rt.secondary_down(20.0, 20.0);
        rt.secondary_up(20.0, 20.0);
        frame(rt);
    }

    fn hears(rt: &mut Runtime<Atrium>, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        frame(rt);
    }

    fn session(extra: Value) -> Value {
        let mut base = json!({"id":"a","name":"A","state":"wait","resumable":true,"permissionMode":"auto"});
        for (key, value) in extra.as_object().expect("session fields") {
            base[key] = value.clone();
        }
        base
    }

    fn hello(session: Value) -> Value {
        json!({"t":"hello","sessions":[session]})
    }

    fn messages(sent: &Receiver<String>) -> Vec<Value> {
        sent.try_iter().map(|text| serde_json::from_str(&text).expect("a sent message")).collect()
    }

    fn find_in_items<'a>(items: &'a [Item], key: &str) -> Option<&'a Item> {
        items.iter().find_map(|item| if item.key.as_deref() == Some(key) { Some(item) } else { item.children.as_deref().and_then(|children| find_in_items(children, key)) })
    }

    fn find_item<'a>(entries: &'a [Entry], key: &str) -> Option<&'a Item> {
        entries.iter().find_map(|entry| {
            let Entry::Item(item) = entry else { return None };
            if item.key.as_deref() == Some(key) { Some(item.as_ref()) } else { item.children.as_deref().and_then(|children| find_in_items(children, key)) }
        })
    }

    fn find_action(entries: &[Entry], key: &str) -> Option<Action> {
        find_item(entries, key).and_then(|item| item.action.clone())
    }

    fn pick(rt: &mut Runtime<Atrium>, key: &str) {
        rt.update(|app, tx| {
            let menu = menu_items(app, "a");
            let action = find_action(&menu.entries, key).unwrap_or_else(|| panic!("no action for {key}"));
            action(app, tx);
        });
        frame(rt);
    }

    #[test]
    fn context_and_under_button_open_tuning() {
        let (mut context, _) = window(context_view);
        hears(&mut context, hello(session(json!({}))));
        context.secondary_down(20.0, 20.0);
        context.secondary_up(20.0, 20.0);
        frame(&mut context);
        assert!(context.presented("context-menu").is_some());

        let (mut under, _) = window(under_view);
        hears(&mut under, hello(session(json!({}))));
        under.click("under-trigger");
        frame(&mut under);
        assert!(under.presented("under-menu").is_some());
    }

    #[test]
    fn claude_capabilities_and_permissions_are_rows() {
        let (mut rt, _) = window(context_view);
        hears(&mut rt, hello(session(json!({}))));
        rt.update(|app, _| {
            let menu = menu_items(app, "a");
            for key in ["model", "effort", "fast", "ultracode", "permissions"] {
                assert!(find_item(&menu.entries, key).is_some(), "missing {key}");
            }
            let permissions = find_item(&menu.entries, "permissions").expect("permissions");
            let children = permissions.children.as_deref().expect("permission choices");
            assert_eq!(children.len(), 4);
            assert!(children.iter().all(|item| !item.key.as_deref().is_some_and(|key| key.contains("bypass") || key.contains("dontAsk"))));
        });
    }

    #[test]
    fn account_switch_returns_to_claude_before_changing_account() {
        let (mut rt, sent) = window(context_view);
        let mut hello = hello(session(json!({"provider":"codex"})));
        hello["workerStatus"] = json!({"codex":"ready"});
        hears(&mut rt, hello);
        hears(
            &mut rt,
            json!({"t":"accounts","accounts":[
                {"id":"","name":"","loggedIn":true},
                {"id":"other","name":"Other","loggedIn":true},
                {"id":"off","name":"Off","loggedIn":false}
            ]}),
        );
        rt.update(|app, _| {
            let menu = menu_items(app, "a");
            assert!(find_item(&menu.entries, "account-off").is_some_and(|item| item.disabled));
        });
        pick(&mut rt, "account-other");
        let sent = messages(&sent);
        let choices: Vec<_> = sent.iter().filter(|message| message["t"] == "switchProvider" || message["t"] == "sessionAccount").collect();
        assert_eq!(choices, [&json!({"t":"switchProvider","sessionId":"a","to":"claude"}), &json!({"t":"sessionAccount","sessionId":"a","account":"other"})]);
    }

    #[test]
    fn agent_models_options_and_actions_follow_the_session() {
        let (mut rt, sent) = window(context_view);
        let mut hello = hello(session(json!({
            "provider": "codex",
            "providerModels": {"codex": "private-model"},
            "providerOptions": {"codex": {"speed": "fast", "mode": "b"}}
        })));
        hello["workerStatus"] = json!({"codex":"ready"});
        hello["workerDetails"] = json!({"codex": {
            "models": [{"id":"known","name":"Known"}],
            "options": [
                {"id":"thought","name":"Thought","category":"thought_level","current":"low","values":[{"id":"low","name":"Low"},{"id":"high","name":"High"}]},
                {"id":"speed","name":"Speed","category":"speed","current":"off","values":[{"id":"off","name":"Off"},{"id":"fast","name":"Fast"}]},
                {"id":"mode","name":"Mode","current":"a","values":[{"id":"a","name":"A"},{"id":"b","name":"B"},{"id":"c","name":"C"}]}
            ]
        }});
        hears(&mut rt, hello);
        rt.update(|app, _| {
            let menu = menu_items(app, "a");
            for key in ["model-", "model-known", "model-private-model", "agent-effort", "switch-speed", "permissions"] {
                assert!(find_item(&menu.entries, key).is_some(), "missing {key}");
            }
            assert!(find_item(&menu.entries, "fast").is_none());
            assert!(find_item(&menu.entries, "ultracode").is_none());
            assert_eq!(find_item(&menu.entries, "switch-speed").and_then(|item| item.checked), Some(true));
        });
        pick(&mut rt, "model-known");
        pick(&mut rt, "option-thought-high");
        pick(&mut rt, "switch-speed");
        pick(&mut rt, "permission-plan");
        let sent = messages(&sent);
        assert!(sent.contains(&json!({"t":"tune","sessionId":"a","model":"known"})));
        assert!(sent.contains(&json!({"t":"tune","sessionId":"a","options":{"thought":"high"}})));
        assert!(sent.contains(&json!({"t":"tune","sessionId":"a","options":{"speed":"off"}})));
        assert!(sent.contains(&json!({"t":"tune","sessionId":"a","permissionMode":"plan"})));
    }

    #[test]
    fn account_search_filters_and_add_opens_account_settings() {
        let (mut rt, _) = window(context_view);
        hears(&mut rt, hello(session(json!({}))));
        hears(
            &mut rt,
            json!({"t":"accounts","accounts":[
                {"id":"","name":"","loggedIn":true},
                {"id":"other","name":"Other","loggedIn":true},
                {"id":"off","name":"Off","loggedIn":false}
            ]}),
        );
        open(&mut rt);
        rt.click("account");
        frame(&mut rt);
        assert!(rt.presented("account-search").is_some());
        key(&mut rt, Key::Text("other".into()));
        assert_eq!(rt.state.menus.query("account-search"), "other");
        assert!(rt.presented("account-other").is_some());
        assert!(rt.presented("account-").is_none());
        assert!(rt.presented("account-off").is_none());
        rt.click("add-account");
        frame(&mut rt);
        assert!(rt.state.state.desk.ui().settings_open);
        assert_eq!(rt.state.state.desk.ui().settings_section, SettingsSection::Accounts);
        assert!(!rt.state.menus.is_open());
    }

    #[test]
    fn a_free_agent_model_commits_once_on_enter_and_blur() {
        let (mut rt, sent) = window(context_view);
        let mut hello = hello(session(json!({"provider":"codex","providerModels":{"codex":"old-model"}})));
        hello["workerStatus"] = json!({"codex":"ready"});
        hello["workerDetails"] = json!({"codex":{"models":[]}});
        hears(&mut rt, hello);
        open(&mut rt);
        assert!(rt.presented("agent-model-input").is_some());
        assert_eq!(rt.state.menus.query("agent-model-input"), "old-model");
        key(&mut rt, Key::Text("new-model".into()));
        assert_eq!(rt.state.menus.query("agent-model-input"), "new-model");
        key(&mut rt, Key::Enter);
        rt.pointer_down(490.0, 390.0);
        rt.pointer_up(490.0, 390.0);
        frame(&mut rt);
        let sent = messages(&sent);
        assert_eq!(sent.iter().filter(|message| message["t"] == "tune" && message["model"] == "new-model").count(), 1);
    }

    #[test]
    fn choosing_a_side_model_closes_only_the_side_list() {
        let (mut rt, _) = window(context_view);
        let mut hello = hello(session(json!({"provider":"codex"})));
        hello["workerStatus"] = json!({"codex":"ready"});
        hello["workerDetails"] = json!({"codex":{"models":[{"id":"known","name":"Known"}]}});
        hears(&mut rt, hello);
        open(&mut rt);
        rt.click("model");
        frame(&mut rt);
        assert!(rt.presented("model-sub-menu").is_some());
        rt.click("model-known");
        frame(&mut rt);
        assert!(rt.state.menus.is_open());
        assert!(rt.presented("model-sub-menu").is_none());
    }
}
