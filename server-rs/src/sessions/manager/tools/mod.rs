//! Browsers, commands and search of sessions.
//!
//! Not carried yet: until it is, a session is given no browser and no other agent, its commands are not probed, it takes
//! no tag of its own and git is not read; what the rest of the list calls here does what a list without them does.

use std::rc::Rc;

use shared::types::SlashCommand;

use super::{BrowserLaunch, SessionManager};
use crate::agents::specs::labels::agent_label;
use crate::claude::process::{LaunchOptions, ProcessHandle, ProcessHandlers};
use crate::i18n::st;
use crate::sessions::session::Session;

impl SessionManager {
    pub(crate) fn spawn_on_agent(&self, _id: &str, launch: LaunchOptions, _handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        let provider = launch.acp.map(|acp| acp.provider).unwrap_or_default();
        Err((st().sessions.provider_missing)(&agent_label(&provider)))
    }

    pub(crate) fn browser_launch(&self, _id: &str) -> BrowserLaunch {
        BrowserLaunch::default()
    }

    /// The tools a process launched with these browsers uses without asking.
    pub(crate) fn tools_allowed_with(&self, _browsers: &BrowserLaunch) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn switch_browsers(&self, _id: &str) {}

    pub(crate) fn has_shared_browser(&self, _id: &str) -> bool {
        false
    }

    pub(crate) fn on_init_commands(&self, _id: &str, _names: Vec<String>) {}

    pub(crate) fn set_command_details(&self, _commands: Vec<SlashCommand>) {}

    pub(crate) fn probe_all(&self) {}

    pub(crate) fn probe_folder(&self, _cwd: &str, _untrusted: bool) {}

    pub(crate) fn tag_from_first_message(&self, _session: &Session, _text: &str) {}

    pub(crate) async fn desktop_source_branch(&self, _id: &str) -> String {
        String::new()
    }

    pub(crate) async fn refresh_open_git(&self) {}

    pub(crate) fn refresh_git(&self, _id: &str) {}

    pub(crate) fn record_agent_turn(&self, _id: &str, _tokens: Option<f64>) {}
}
