//! Model, effort, ultracode, fast mode and permission mode, on Claude Code and on the other agents.

use std::rc::Rc;

use serde_json::json;
use shared::types::{Effort, OrEmpty, TuneChange};

use super::request;
use crate::base::json::Json;
use crate::claude::process::ProcessHandle;
use crate::i18n::st;
use crate::sessions::session::{Inner, Session};

impl Session {
    /// Another model, effort ('' : the default), ultracode, fast mode or permission mode. A running process takes it at once,
    /// as the Agent SDK does it (checked with 2.1.303 through get_settings); the next launches pass it as --model, --effort,
    /// --settings and --permission-mode.
    pub async fn tune(&self, change: TuneChange) -> Result<(), String> {
        let process = self.live();
        let provider = self.get().info.provider.clone();
        let model = {
            let info = &self.get().info;
            let current = match &provider {
                Some(provider) => info.provider_models.as_ref().and_then(|models| models.get(provider.as_str())).map_or("", String::as_str),
                None => &info.model,
            };
            change.model.clone().filter(|model| model != current)
        };
        let change = match &provider {
            Some(provider) => self.agent_change(provider.as_str(), change)?,
            None => change,
        };
        let (effort, ultracode, fast_mode, permission_mode) = {
            let info = &self.get().info;
            (
                change.effort.map(|OrEmpty(effort)| effort).filter(|effort| *effort != info.effort),
                change.ultracode.filter(|on| *on != info.ultracode.unwrap_or(false)),
                change.fast_mode.filter(|on| *on != info.fast_mode.unwrap_or(false)),
                change.permission_mode.filter(|mode| *mode != info.permission_mode),
            )
        };
        let options = match (change.options, &provider) {
            (Some(_), None) => return Err(st().sessions.agent_only.to_owned()),
            (options, _) => options,
        };
        {
            let mut inner = self.set();
            let info = &mut inner.info;
            if let (Some(options), Some(provider)) = (&options, &provider) {
                let kept = info.provider_options.get_or_insert_default();
                let mut own = kept.get(provider.as_str()).cloned().unwrap_or_default();
                for (id, value) in options.iter() {
                    if value.is_empty() {
                        own.remove(id);
                    } else {
                        own.insert(id.to_owned(), value.clone());
                    }
                }
                if own.is_empty() {
                    kept.remove(provider.as_str());
                } else {
                    kept.insert(provider.as_str().to_owned(), own);
                }
                // shown at once: the agent says what it is really on when it answers
                for option in info.agent_options.iter_mut().flatten() {
                    let chosen = options.get(&option.id).filter(|chosen| option.values.iter().any(|value| value.id == **chosen));
                    if let Some(chosen) = chosen {
                        option.current.clone_from(chosen);
                    }
                }
            }
            // on another agent, the model is that agent's (provider_models), and only the model and the mode apply at once
            if let Some(model) = &model {
                match &provider {
                    Some(provider) => {
                        let models = info.provider_models.get_or_insert_default();
                        if model.is_empty() {
                            models.remove(provider.as_str());
                        } else {
                            models.insert(provider.as_str().to_owned(), model.clone());
                        }
                    }
                    None => info.model.clone_from(model),
                }
                // the model in use is known again at the next init; until then the session shows the one asked for
                info.active_model.clear();
            }
            if let Some(effort) = &effort {
                info.effort.clone_from(effort);
            }
            if let Some(on) = ultracode {
                info.ultracode = on.then_some(true);
            }
            // why Claude Code does not serve it is known again at the next init or turn's end
            if let Some(on) = fast_mode {
                info.fast_mode = on.then_some(true);
                info.fast_mode_blocked = None;
            }
            if let Some(mode) = &permission_mode {
                info.permission_mode = mode.clone();
            }
        }
        self.publish();
        if provider.is_some() {
            return self.tune_agent(process, model, permission_mode, options).await;
        }
        let Some(process) = process else { return Ok(()) };
        if let Some(model) = model {
            let model = if model.is_empty() { "default" } else { &model };
            process.control(request(json!({ "subtype": "set_model", "model": model }))).await?;
        }
        if let Some(effort) = effort {
            process.control(request(json!({ "subtype": "apply_flag_settings", "settings": { "effortLevel": effort.as_ref().map(Effort::as_str) } }))).await?;
        }
        // Claude Code takes "manual" as its "default" mode
        if let Some(mode) = permission_mode {
            process.control(request(json!({ "subtype": "set_permission_mode", "mode": mode.as_str() }))).await?;
        }
        if let Some(on) = fast_mode {
            self.apply_or_undo(&process, json!({ "fastMode": on }), |inner| inner.info.fast_mode = (!on).then_some(true)).await?;
        }
        // refused when dynamic workflows are off in Claude Code's /config
        if let Some(on) = ultracode {
            self.apply_or_undo(&process, json!({ "ultracode": on }), |inner| inner.info.ultracode = (!on).then_some(true)).await?;
        }
        Ok(())
    }

    /// Flag settings for the running process: refused, the session stays as it was (`undo`).
    async fn apply_or_undo(&self, process: &Rc<dyn ProcessHandle>, settings: serde_json::Value, undo: impl FnOnce(&mut Inner)) -> Result<(), String> {
        let applied = process.control(request(json!({ "subtype": "apply_flag_settings", "settings": settings }))).await;
        if applied.is_err() {
            undo(&mut self.set());
            self.publish();
        }
        applied.map(drop)
    }

    /// Why Claude Code does not serve fast mode (None: it does), shown only while the session asks for it.
    pub(crate) fn on_fast_mode(&self, blocked: Option<String>) {
        let shown = blocked.filter(|_| self.get().info.fast_mode == Some(true));
        if shown == self.get().info.fast_mode_blocked {
            return;
        }
        self.set().info.fast_mode_blocked = shown;
        self.publish();
    }

    /// Claude Code settings changed in Snowkite (null: back to Claude Code's own): a running process takes them at once.
    pub async fn apply_settings(&self, changes: Json) -> Result<(), String> {
        let Some(process) = self.live() else { return Ok(()) };
        process.control(request(json!({ "subtype": "apply_flag_settings", "settings": changes }))).await.map(drop)
    }
}
