//! The agent and model fields shared by triggers and pipelines.

use rune::{El, TextEdit, Tx, col, row};
use rune_kit::headless::text_field::TextField;
use snowkite_core::protocol::{Preferences, WorkerCli, WorkerModel};
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::state::store::Store;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::words::t;

use crate::kit::{Opt, select};
use crate::theme::{Theme, sizes};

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

/// The model of an agent: one of its listed models, else a name typed, trimmed and limited to 80 UTF-16 units.
#[allow(clippy::too_many_arguments)]
pub fn agent_model<S: 'static>(
    key: &str,
    models: &[WorkerModel],
    value: &str,
    open: bool,
    edit: &TextEdit,
    theme: &Theme,
    layer: &mut Vec<El>,
    kept: impl for<'a> Fn(&'a mut S) -> &'a mut TextEdit + Clone + 'static,
    on_open: impl Fn(&mut S, bool, &mut Tx) + 'static,
    on_choose: impl Fn(&mut S, &str, &mut Tx) + 'static,
    on_edit: impl Fn(&mut S, &mut Tx) + 'static,
) -> El {
    if !models.is_empty() {
        let mut options = vec![Opt::new("", t().composer.tune.agent_default)];
        options.extend(models.iter().map(|model| {
            let name = if model.name.is_empty() { &model.id } else { &model.name };
            Opt::new(model.id.clone(), name.clone())
        }));
        if !value.is_empty() && !models.iter().any(|model| model.id == value) {
            options.push(Opt::new(value, value));
        }
        return select(key, t().composer.tune.model, options, Some(value), open).on_open(on_open).on_choose(on_choose).build(theme, layer);
    }
    let c = &theme.colors;
    let field =
        TextField::input(edit, sizes::BODY).key(key).label(t().composer.tune.model).placeholder(t().composer.tune.agent_default, c.text_faint).on_edit(kept.clone()).on_change(
            move |state: &mut S, tx: &mut Tx| {
                let trimmed = kept(state).text.trim().to_owned();
                if kept(state).text != trimmed {
                    kept(state).replace_text(&trimmed);
                }
                on_edit(state, tx);
            },
        );
    let input = field.build().color(c.text).no_focus_ring().input_budget(rune::InputBudget::utf16_user(80)).spellcheck(false);
    let body = row()
        .role("textbox")
        .w_full()
        .min_h(sizes::HEIGHT)
        .px(10.0)
        .gap(6.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .fill(c.field)
        .border(1.0, c.line)
        .child(input.grow(1.0).min_w(0.0));
    col()
        .key(format!("{key}-box"))
        .w_full()
        .shrink()
        .radius(sizes::RADIUS_MD)
        .focus_within_ring(1.0, -1.0, c.accent.alpha(0.6))
        .focus_within_ring(3.0, 0.0, c.accent.alpha(0.14))
        .child(body)
}
