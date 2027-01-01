//! The agents of the onboarding (setup-agents.ts).

use std::collections::BTreeMap;

use super::catalog::catalog_agent;
use crate::protocol::{ClaudeAccount, ClaudeInfo, Preferences, WorkerSignIn};
use crate::rules::providers::{AskMode, CLAUDE_INSTALL, agent_clis, is_built_in, new_session_provider, provider_info, sign_in_command};
use crate::words::server_on_windows;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SetupState {
    Ready,
    SignedOut,
    Missing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetupAgent {
    /// an agent's id, or "claude"
    pub cli: String,
    pub state: SetupState,
}

/// Whether the settings have this agent on (`agentOn`, shared/protocol.ts).
fn agent_on(cli: &str, preferences: &Preferences) -> bool {
    let built_in = match cli {
        "codex" => preferences.codex_worker,
        "gemini" => preferences.gemini_worker,
        "kimi" => preferences.kimi_worker,
        "opencode" => preferences.opencode_worker,
        _ => return preferences.agents.iter().flatten().any(|agent| agent.id == cli && agent.on),
    };
    built_in != Some(false)
}

pub fn setup_agents(claude: Option<&ClaudeInfo>, account: Option<&ClaudeAccount>, status: &BTreeMap<String, WorkerSignIn>, preferences: &Preferences) -> Vec<SetupAgent> {
    let first = match claude {
        Some(claude) if claude.found => {
            if account.is_some_and(|account| account.logged_in) {
                SetupState::Ready
            } else {
                SetupState::SignedOut
            }
        }
        _ => SetupState::Missing,
    };
    let others = agent_clis(preferences.agents.as_deref().unwrap_or_default())
        .into_iter()
        .filter(|cli| agent_on(cli, preferences) && (is_built_in(cli) || status.contains_key(cli)))
        .map(|cli| {
            let state = match status.get(&cli) {
                Some(WorkerSignIn::Ready) => SetupState::Ready,
                Some(_) => SetupState::SignedOut,
                None => SetupState::Missing,
            };
            SetupAgent { cli, state }
        });
    std::iter::once(SetupAgent { cli: "claude".to_owned(), state: first }).chain(others).collect()
}

/// The agent the onboarding starts on: the one picked while it is ready, else the one a new session would take.
pub fn setup_default(agents: &[SetupAgent], picked: Option<&str>, saved: &Preferences) -> Option<String> {
    let ready: Vec<String> = agents.iter().filter(|agent| agent.state == SetupState::Ready).map(|agent| agent.cli.clone()).collect();
    if ready.is_empty() {
        return None;
    }
    if let Some(picked) = picked.filter(|&picked| ready.iter().any(|cli| cli == picked)) {
        return Some(picked.to_owned());
    }
    let claude = ready.iter().any(|cli| cli == "claude");
    let others: Vec<String> = ready.into_iter().filter(|cli| cli != "claude").collect();
    let added = saved.agents.as_deref().unwrap_or_default();
    let order = saved.provider_fallback_order.as_deref().unwrap_or_default();
    Some(new_session_provider(saved.default_provider.as_deref(), added, order, &others, claude))
}

/// What installs an agent on this computer; empty when its maker gives no line for it.
pub fn install_command(cli: &str, windows: bool) -> String {
    if cli == "claude" {
        return CLAUDE_INSTALL.to_owned();
    }
    if let Some(info) = provider_info(cli) {
        return if windows { info.install_windows } else { info.install_unix }.to_owned();
    }
    let install = catalog_agent(cli).and_then(|agent| agent.install.as_ref());
    install.and_then(|install| if windows { install.windows.clone() } else { Some(install.unix.clone()) }).unwrap_or_default()
}

fn install_line(windows: &'static str, unix: &'static str, wsl: &'static str) -> &'static str {
    match (cfg!(windows), server_on_windows()) {
        (true, true) => windows,
        (true, false) => wsl,
        (false, _) => unix,
    }
}

pub fn install_git() -> &'static str {
    install_line("winget install Git.Git", "xcode-select --install", "sudo apt install git")
}

pub fn install_gh() -> &'static str {
    install_line("winget install --id GitHub.cli", "brew install gh", "sudo apt install gh")
}

pub fn install_glab() -> &'static str {
    install_line("winget install --id GLab.GLab", "brew install glab", "sudo apt install glab")
}

/// What to run in a terminal to sign in; Kimi's own is a command typed in it.
pub fn sign_in_line(cli: &str) -> String {
    if cli == "kimi" { "kimi".to_owned() } else { sign_in_command(cli) }
}

/// The mode asked for, or the next one the agent has, or its last.
pub fn ask_mode_for(modes: &[AskMode], wanted: AskMode) -> AskMode {
    modes.iter().find(|&&mode| mode as u8 >= wanted as u8).or(modes.last()).copied().unwrap_or(wanted)
}
