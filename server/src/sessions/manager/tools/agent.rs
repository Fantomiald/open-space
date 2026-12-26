//! A session's process on another agent than Claude Code, and what its turns go to in the usage ledger.

use std::path::Path;
use std::rc::Rc;

use shared::types::{AgentTurn, Num};

use crate::agents::session::AgentSessionLaunch;
use crate::agents::specs::labels::agent_label;
use crate::base::json;
use crate::browser::session::has_shared_browser;
use crate::claude::process::{AcpIdentity, LaunchOptions, ProcessHandle, ProcessHandlers, acp_identity_prompt};
use crate::i18n::st;
use crate::sessions::manager::{BrowserLaunch, SessionManager};
use crate::settings::agent_roles::role_text;
use crate::tools::catalog::agent_runner;

/// Where the open-space MCP server of a --mcp-config answers over HTTP.
fn open_space_url(config: &str) -> Option<String> {
    let config = json::parse(config)?;
    config["mcpServers"]["open-space"]["url"].as_str().filter(|url| !url.is_empty()).map(str::to_owned)
}

impl SessionManager {
    /// The environment of the workers plus its os-secret variables, the open-space MCP server over HTTP, an identity that
    /// names its provider, and the model chosen for it.
    pub(crate) fn spawn_on_agent(&self, id: &str, mut launch: LaunchOptions, handlers: ProcessHandlers) -> Result<Rc<dyn ProcessHandle>, String> {
        let acp = launch.acp.take().ok_or_else(|| (st().sessions.provider_missing)(&agent_label("")))?;
        let label = agent_label(&acp.provider);
        let factory = self.deps.spawn_acp_process().ok_or_else(|| (st().sessions.provider_missing)(&label))?;
        if self.deps.agent_off(&acp.provider) {
            return Err((st().sessions.provider_off)(&label));
        }
        let info = self.get(id).map(|session| session.snapshot());
        let untrusted = info.as_ref().map(|info| info.untrusted == Some(true));
        let open_space_url = self.deps.open_space_mcp(id, untrusted == Some(true)).and_then(|config| open_space_url(&config));
        let model = info.as_ref().and_then(|info| info.provider_models.as_ref()?.get(&acp.provider).cloned());
        let options = info.as_ref().and_then(|info| info.provider_options.as_ref()?.get(&acp.provider).cloned());
        launch.model = model.unwrap_or_else(|| self.deps.provider_model(&acp.provider));
        launch.env = self.deps.secret_env(id);
        // a role (a run's, a pipeline agent's) is read as text: the agent has no --agent
        let role = launch.agent.as_ref().map(|agent| role_text(Path::new(&launch.cwd), agent, &self.deps.home())).unwrap_or_default();
        // its Playwright servers, for a trusted folder as under Claude: its own browser and the shared one, never the
        // user's Chrome nor the testers (Claude Code's); kept as launched, so the shared browser lets it in
        let mcp_config = if untrusted == Some(false) { self.browser_launch(id).mcp_config } else { None };
        self.state.borrow_mut().launched_browsers.insert(id.to_owned(), BrowserLaunch { mcp_config: mcp_config.clone(), ..Default::default() });
        (launch.mcp_config, launch.agents, launch.chrome) = (mcp_config, None, false);
        launch.tools_mcp = self.tools_mcp(id, &agent_runner(&acp.provider), &launch);
        let added = self.deps.added_agents();
        let system_prompt = acp_identity_prompt(&AcpIdentity {
            name: launch.run_of.as_deref().unwrap_or(&launch.name),
            provider: &acp.provider,
            user: &launch.user,
            note: &launch.note,
            pending: open_space_url.is_some(),
            ways: launch.ways.as_ref(),
            role: &role,
            worktree: launch.worktree.as_ref(),
            run: launch.run,
            browser: launch.mcp_config.is_some(),
            shared: has_shared_browser(launch.mcp_config.as_deref()),
            added_agents: &added,
        });
        let strict_modes = info.is_some_and(|info| info.strict_modes);
        factory(AgentSessionLaunch { session: launch, acp, system_prompt, open_space_url, options: options.unwrap_or_default(), strict_modes }, handlers)
    }

    /// A turn on an agent goes to the usage ledger with the dollars the agent reported since the last one; a Claude Code
    /// turn is read from its transcripts instead.
    pub(crate) fn record_agent_turn(&self, id: &str, tokens: Option<f64>) {
        let cost = self.state.borrow_mut().agent_spent.remove(id);
        let Some(info) = self.get(id).map(|session| session.snapshot()) else { return };
        let Some(provider) = info.provider else { return };
        let chosen = info.provider_models.as_ref().and_then(|models| models.get(&provider).cloned());
        let model = Some(info.active_model).filter(|model| !model.is_empty()).or(chosen).unwrap_or_default();
        self.deps.agent_turn(AgentTurn {
            at: Num(self.deps.now()),
            provider,
            model,
            project: info.cwd,
            tokens: tokens.filter(|tokens| *tokens != 0.0).map(Num),
            cost_usd: cost.filter(|cost| *cost != 0.0).map(Num),
        });
    }
}
