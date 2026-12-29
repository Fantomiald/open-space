//! What is asked of one session by its id: its name and settings, what it leaves pending, its shell and its keys. An
//! unknown session is said so.

use std::future::Future;
use std::path::Path;

use shared::types::{InspectView, Inspection, KeysCard, McpAction, ProviderCapability, PullRequestLink, SecretEntry, TuneChange};

use crate::agents::specs::agents::spec_of;
use crate::base::text;
use crate::claude::process::has_sandbox;
use crate::i18n::st;
use crate::keys::secrets::KeyConsent;
use crate::sessions::manager::SessionManager;
use crate::sessions::manager::core::names::MAX_NAME;
use crate::settings::accounts::main_config;

impl SessionManager {
    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        let clean = text::slice(text::trim(name), 0, Some(MAX_NAME));
        let clean = text::trim(&clean);
        if clean.is_empty() {
            return Err(st().sessions.empty_name.to_owned());
        }
        self.session(id)?.rename(&self.free_name(clean, id));
        Ok(())
    }

    pub async fn tune(&self, id: &str, change: TuneChange) -> Result<(), String> {
        self.session(id)?.tune(change).await
    }

    pub fn set_pending(&self, id: &str, items: &serde_json::Value) -> Result<Vec<String>, String> {
        Ok(self.session(id)?.set_pending(items))
    }

    pub fn dismiss_pending(&self, id: &str, item: &str) -> Result<(), String> {
        self.session(id)?.dismiss_pending(item);
        Ok(())
    }

    /// The pull requests linked to a session; nothing for a session gone meanwhile.
    pub fn set_pull_requests(&self, id: &str, links: Vec<PullRequestLink>) {
        if let Some(session) = self.get(id) {
            session.set_pull_requests(links);
        }
    }

    /// Whether the pushes of the session's own shell ask the user first (git/changes/pilot.rs).
    pub fn hold_pushes(&self, id: &str, on: bool) {
        if let Some(session) = self.get(id) {
            session.hold_pushes(on);
        }
    }

    /// What a session spent so far at list prices, 0 for one that is gone.
    pub fn spent(&self, id: &str) -> f64 {
        self.get(id).map_or(0.0, |session| session.spent_so_far())
    }

    pub async fn remote_control(&self, id: &str, enabled: bool) -> Result<(), String> {
        if enabled {
            self.require_can(id, &ProviderCapability::Remote)?;
        }
        self.session(id)?.set_remote(enabled).await
    }

    pub async fn inspect(&self, id: &str, view: InspectView) -> Result<Inspection, String> {
        self.require_can(id, &ProviderCapability::Views)?;
        self.session(id)?.inspect(view).await
    }

    pub async fn mcp_action(&self, id: &str, server: &str, action: McpAction) -> Result<Option<String>, String> {
        self.require_can(id, &ProviderCapability::Views)?;
        self.session(id)?.mcp_action(server, action).await
    }

    pub async fn shell(&self, id: &str, command: &str) -> Result<(), String> {
        self.session(id)?.shell(command).await
    }

    pub fn stop_shell(&self, id: &str, shell_id: &str) -> Result<(), String> {
        self.session(id)?.stop_shell(shell_id);
        Ok(())
    }

    pub async fn stop_task(&self, id: &str, task_id: &str) -> Result<(), String> {
        self.session(id)?.stop_task(task_id).await
    }

    pub fn ask_secrets(&self, id: &str, names: Vec<String>, why: &str, keys: Option<KeysCard>) -> Result<impl Future<Output = Option<Vec<String>>> + use<>, String> {
        self.session(id)?.ask_secrets(names, why, keys)
    }

    pub fn ask_command(&self, id: &str, command: &str, cwd: &str, names: &[String]) -> Result<impl Future<Output = bool> + use<>, String> {
        self.session(id)?.ask_command(command, cwd, names)
    }

    pub fn sandboxed(&self, id: &str) -> bool {
        let Some(session) = self.get(id) else { return true };
        let info = session.snapshot();
        if let Some(provider) = info.provider.filter(|provider| provider != "claude") {
            return spec_of(&provider).sandbox;
        }
        let env = self.deps.accounts().and_then(|accounts| accounts.env(&self.account_of(id)).ok()).unwrap_or_default();
        let config = main_config(&env, &self.deps.home().to_string_lossy()).dir;
        has_sandbox(&config, Path::new(&info.cwd))
    }

    /// Keys the user gave a session, in the box of an `os-secret ask` (`request_id`) or on their own, and the keys of the
    /// vault they handed over (`consent`): the names kept.
    pub fn give_secrets(&self, id: &str, request_id: Option<&str>, entries: &[SecretEntry], consent: &KeyConsent) -> Result<Vec<String>, String> {
        let session = self.session(id)?;
        let kept = self.deps.secrets().map(|secrets| secrets.give(id, entries, consent)).unwrap_or_default();
        if kept.is_empty() {
            return Err(st().sessions.no_secret.to_owned());
        }
        if let Some(request_id) = request_id {
            session.secrets_given(request_id)?;
        }
        Ok(kept)
    }

    /// Forgets the keys of a session: these ones, or all of them.
    pub fn forget_secrets(&self, id: &str, names: Option<&[String]>) -> Result<(), String> {
        self.session(id)?;
        let Some(secrets) = self.deps.secrets() else { return Ok(()) };
        match names {
            None => secrets.drop_keys(id, None),
            Some(names) => names.iter().for_each(|name| secrets.drop_keys(id, Some(name))),
        }
        Ok(())
    }
}
