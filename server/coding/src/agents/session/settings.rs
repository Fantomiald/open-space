//! What a session on an agent is set to: its permission mode, its model, its other options. Never a mode or a value that
//! skips the agent's permission prompts or leaves the folder's sandbox.

use std::collections::BTreeMap;
use std::rc::Rc;

use futures_util::future::{FutureExt, LocalBoxFuture};
use serde_json::{Value, json};
use shared::accounts::agents::{effort_option, governs_permissions, speed_option, switch_of};
use shared::types::{PermissionMode, WorkerOption};

use super::process::Bridge;
use crate::agents::acp::options::{current_mode, model_choices, offered_modes, option_choices, pick_mode};
use crate::agents::specs::agents::{forbidden_mode, spec_of};
use crate::agents::specs::labels::agent_label;
use crate::base::json::{Json, as_string, stringify};
use crate::i18n::st;

type Controlled = LocalBoxFuture<'static, Result<Json, String>>;

fn answer(value: Value) -> Json {
    match value {
        Value::Object(answer) => answer,
        _ => Json::new(),
    }
}

impl Bridge {
    /// Whether this agent's mode never asks before acting, by its spec or by what it says of itself.
    pub fn forbidden(&self, id: &str) -> bool {
        let described = self.state.borrow().session.as_ref().and_then(|session| offered_modes(session).into_iter().find(|mode| mode.id == id));
        let (name, description) = described.map(|mode| (mode.name, mode.description)).unwrap_or_default();
        forbidden_mode(&spec_of(&self.provider), id, &name, &description)
    }

    /// The agent's mode for a permission mode: the first of AgentSpec::session_modes it offers that asks before acting
    /// (forbidden_mode), set when `always` or when it is in another. One it does not offer fails, but an agent Snowkite knows
    /// nothing about (lenient_modes) keeps its own default then, unless that one never asks, and except for plan, which
    /// must never write.
    pub async fn apply_mode(&self, mode: PermissionMode, always: bool) -> Result<(), String> {
        let Some(session) = self.state.borrow().session.clone() else { return Ok(()) };
        let spec = spec_of(&self.provider);
        let wanted: Vec<&str> = spec.session_modes(&mode).iter().copied().filter(|id| !self.forbidden(id)).collect();
        let offered = pick_mode(&session, &wanted);
        if offered.is_none() && spec.lenient_modes {
            if self.launch.borrow().strict_modes {
                return Err((st().sessions.agent_unknown_modes)(&agent_label(&self.provider)));
            }
            if mode != PermissionMode::Plan {
                let kept = self.state.borrow().default_mode.clone();
                let Some(kept) = kept else { return Ok(()) };
                if self.forbidden(&kept) {
                    return Err((st().sessions.agent_forbidden_mode)(&kept));
                }
                if self.state.borrow().mode.as_deref() != Some(&kept) && self.agent().set_mode(&session, &kept).await.map_err(|error| error.to_string())? {
                    self.state.borrow_mut().mode = Some(kept);
                }
                return Ok(());
            }
        }
        let Some(target) = offered.or_else(|| wanted.first().map(|first| (*first).to_owned())) else {
            return Err((st().sessions.agent_forbidden_mode)(spec.session_modes(&mode).first().copied().unwrap_or(mode.as_str())));
        };
        if !always && self.state.borrow().mode.as_deref() == Some(&target) {
            return Ok(());
        }
        if !self.agent().set_mode(&session, &target).await.map_err(|error| error.to_string())? {
            return Err((st().sessions.provider_mode)(&target));
        }
        self.state.borrow_mut().mode = Some(target);
        Ok(())
    }

    /// The agent moved itself into a mode that never asks: its turn ends there, and the process with it.
    pub fn watch_mode(&self) {
        let (set, mode) = {
            let state = self.state.borrow();
            (state.mode_set, state.mode.clone())
        };
        let Some(mode) = mode.filter(|mode| set && self.forbidden(mode)) else { return };
        self.state.borrow_mut().mode_set = false;
        let running = self.running();
        self.interrupt_now();
        // while it opens, this one result is the answer to the message that waits
        self.fail((st().sessions.agent_forbidden_mode)(&mode));
        if !running {
            self.drop_waiting();
        }
        self.state.borrow_mut().stopping = true;
        self.agent().close();
    }

    pub fn set_model(self: Rc<Self>, asked: &str) -> Controlled {
        let model = if asked == "default" { String::new() } else { asked.to_owned() };
        self.launch.borrow_mut().session.model.clone_from(&model);
        async move {
            if let Some(session) = self.opened().await
                && !model.is_empty()
            {
                let options = self.agent().set_model(&session, &model).await.map_err(|error| error.to_string())?;
                let Some(options) = options else { return Err((st().sessions.agent_model)(&model)) };
                self.configure(options);
                self.apply_choices().await;
            }
            Ok(answer(json!({ "model": self.model() })))
        }
        .boxed_local()
    }

    /// The agent's own options a session may be set to: never one that governs what it may do without asking, nor a value
    /// that says it never asks.
    fn offered(&self) -> Vec<WorkerOption> {
        let spec = spec_of(&self.provider);
        let choices = self.state.borrow().session.as_ref().map(|session| option_choices(&session.config_options)).unwrap_or_default();
        choices
            .into_iter()
            .filter(|option| !governs_permissions(&option.id, &option.name, option.category.as_deref()))
            .map(|mut option| {
                option.values.retain(|value| !forbidden_mode(&spec, &value.id, &value.name, value.description.as_deref().unwrap_or_default()));
                option
            })
            .filter(|option| option.values.len() > 1)
            .collect()
    }

    /// What the session wants of the agent's options: a run's effort and fast mode for the options of those categories,
    /// then what was chosen by id.
    fn wanted(&self, offered: &[WorkerOption]) -> BTreeMap<String, String> {
        let launch = self.launch.borrow();
        let mut wanted = BTreeMap::new();
        if let (Some(option), Some(effort)) = (effort_option(offered), &launch.session.effort) {
            wanted.insert(option.id.clone(), effort.as_str().to_owned());
        }
        if let Some(option) = speed_option(offered).filter(|_| launch.session.fast_mode)
            && let Some(switch) = switch_of(option)
        {
            wanted.insert(option.id.clone(), switch.on);
        }
        wanted.extend(launch.options.iter().map(|(id, value)| (id.to_owned(), value.clone())));
        wanted
    }

    /// Sets the options chosen for the session that the agent offers and is not on yet, one at a time: setting one may
    /// change the others (a model that takes other efforts). A choice the agent does not offer now is kept for later.
    pub async fn apply_choices(&self) {
        let mut tried = Vec::new();
        loop {
            let offered = self.offered();
            let wanted = self.wanted(&offered);
            let next = offered.iter().filter(|option| !tried.contains(&option.id)).find_map(|option| {
                let value = wanted.get(&option.id).filter(|value| **value != option.current && option.values.iter().any(|each| each.id == **value))?;
                Some((option.id.clone(), value.clone()))
            });
            let Some((id, value)) = next else { return };
            let Some(session) = self.state.borrow().session.clone() else { return };
            tried.push(id.clone());
            if let Ok(Some(options)) = self.agent().set_option(&session, &id, &value).await {
                self.configure(options);
            }
        }
    }

    pub fn set_options(self: Rc<Self>, changes: &Json) -> Controlled {
        {
            let mut launch = self.launch.borrow_mut();
            for (id, value) in changes {
                // what JavaScript holds false takes the choice back
                if matches!(value, Value::Null | Value::Bool(false)) || value.as_str() == Some("") || value.as_f64() == Some(0.0) {
                    launch.options.remove(id);
                } else {
                    launch.options.insert(id.clone(), as_string(value, "").to_owned());
                }
            }
        }
        async move {
            if self.opened().await.is_some() {
                self.apply_choices().await;
            }
            Ok(Json::new())
        }
        .boxed_local()
    }

    /// A mode whose variables differ (AgentSpec::mode_env) needs the agent started again: the turn under way is cancelled
    /// and the change refused, so the session relaunches it; Snowkite's own gate (allowed_by_rules) reads it at once, so what
    /// is left of the turn already keeps plan's limits.
    pub fn set_permission_mode(self: Rc<Self>, mode: PermissionMode) -> Controlled {
        self.launch.borrow_mut().session.permission_mode = mode.clone();
        if spec_of(&self.provider).mode_env(&mode) != self.mode_env {
            let running = self.running();
            self.state.borrow_mut().denied_in_turn |= running;
            self.interrupt_now();
            return async { Err(st().sessions.agent_mode_at_start.to_owned()) }.boxed_local();
        }
        async move {
            if self.opened().await.is_some() {
                self.apply_mode(mode, false).await?;
            }
            Ok(Json::new())
        }
        .boxed_local()
    }

    /// The session's options as the agent now says them.
    pub fn configure(&self, options: Vec<Value>) {
        {
            let mut state = self.state.borrow_mut();
            let Some(session) = state.session.as_mut() else { return };
            session.config_options = options;
            if let Some(mode) = current_mode(session) {
                state.mode = Some(mode);
            }
        }
        self.tell_models();
        self.tell_options();
        self.watch_mode();
    }

    pub fn tell_options(&self) {
        let options = self.offered();
        let told = stringify(&options);
        if told == self.state.borrow().options_told {
            return;
        }
        self.state.borrow_mut().options_told = told;
        self.emit(json!({ "type": "system", "subtype": "options_changed", "options": options }));
        if !options.is_empty() {
            self.deps.options(&self.provider, options);
        }
    }

    pub fn tell_models(&self) {
        let models = self.state.borrow().session.as_ref().map(|session| model_choices(&session.config_options)).unwrap_or_default();
        let told = stringify(&models);
        if models.is_empty() || told == self.state.borrow().models_told {
            return;
        }
        self.state.borrow_mut().models_told = told;
        self.deps.models(&self.provider, models);
    }
}
