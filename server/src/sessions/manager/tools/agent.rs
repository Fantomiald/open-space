//! A session's process on another agent than Claude Code, and what its turns go to in the usage ledger.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use shared::types::{AgentTurn, Num};

use crate::agents::session::AgentSessionLaunch;
use crate::agents::specs::labels::agent_label;
use crate::base::json;
use crate::base::text::trim;
use crate::browser::session::has_shared_browser;
use crate::claude::process::{AcpIdentity, LaunchOptions, ProcessHandle, ProcessHandlers, acp_identity_prompt};
use crate::i18n::st;
use crate::sessions::manager::{BrowserLaunch, SessionManager};
use crate::sessions::store::shared_memory::{Places, SharedMemory, SharedNotes, shared_memory};
use crate::settings::accounts::main_config;
use crate::settings::agent_roles::role_text;
use crate::tools::catalog::agent_runner;

/// Where the open-space MCP server of a --mcp-config answers over HTTP.
fn open_space_url(config: &str) -> Option<String> {
    let config = json::parse(config)?;
    config["mcpServers"]["open-space"]["url"].as_str().filter(|url| !url.is_empty()).map(str::to_owned)
}

/// The rules the user wrote for the other agents, "" without any.
fn rules_prompt(user: &str, memory: &SharedMemory) -> String {
    let files: Vec<String> = memory.rules.iter().map(|rule| format!("<rules file=\"{}\">\n{}\n</rules>", rule.path.display(), rule.text)).collect();
    if files.is_empty() { String::new() } else { (st().prompt.shared_rules)(trim(user), &files.join("\n\n")) }
}

/// Those rules, then the list of the notes, as an agent reads them.
fn memory_prompt(user: &str, memory: &SharedMemory) -> String {
    let notes = memory.notes.as_ref().map(|folder| (st().prompt.shared_notes)(trim(user), &folder.to_string_lossy(), &memory.index, memory.cut));
    let parts = [Some(rules_prompt(user, memory)), notes];
    parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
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
        let memory = if untrusted == Some(false) { self.memory_for(id, &acp.provider, &launch) } else { None };
        match memory.as_ref().and_then(|memory| memory.notes.clone()) {
            Some(notes) => self.state.borrow_mut().shared_notes.insert(id.to_owned(), notes),
            None => self.state.borrow_mut().shared_notes.remove(id),
        };
        let memory = memory.map(|memory| memory_prompt(&launch.user, &memory)).unwrap_or_default();
        let added = self.deps.added_agents();
        let system_prompt = acp_identity_prompt(&AcpIdentity {
            name: launch.run_of.as_deref().unwrap_or(&launch.name),
            provider: &acp.provider,
            user: &launch.user,
            note: &launch.note,
            pending: open_space_url.is_some(),
            ways: launch.ways.as_ref(),
            role: &role,
            memory: &memory,
            worktree: launch.worktree.as_ref(),
            run: launch.run,
            browser: launch.mcp_config.is_some(),
            shared: has_shared_browser(launch.mcp_config.as_deref()),
            added_agents: &added,
        });
        let strict_modes = info.is_some_and(|info| info.strict_modes);
        factory(AgentSessionLaunch { session: launch, acp, system_prompt, open_space_url, options: options.unwrap_or_default(), strict_modes }, handlers)
    }

    /// Where Snowkite keeps the notes of the projects Claude Code has none for.
    pub(super) fn own_notes(&self) -> PathBuf {
        self.deps.config().data_dir.join("memory")
    }

    /// Claude Code is told the rules of the other agents. It reads and writes the notes by itself, wherever they are.
    pub(crate) fn share_with_claude(&self, id: &str, launch: &mut LaunchOptions) -> Result<(), String> {
        self.state.borrow_mut().shared_notes.remove(id);
        let Some(memory) = self.memory_for(id, "claude", launch) else { return Ok(()) };
        launch.shared_rules = rules_prompt(&launch.user, &memory);
        if let Some(own) = memory.notes.filter(|notes| notes.starts_with(self.own_notes())) {
            std::fs::create_dir_all(&own).map_err(|error| error.to_string())?;
            launch.memory = Some(own);
        }
        Ok(())
    }

    /// What a session on `provider` shares with the other agents, when the user wants it.
    fn memory_for(&self, id: &str, provider: &str, launch: &LaunchOptions) -> Option<SharedMemory> {
        if !self.deps.share_memory() {
            return None;
        }
        let home = self.deps.home();
        let account = self.deps.accounts().and_then(|accounts| accounts.env(&self.account_of(id)).ok()).unwrap_or_default();
        let config = main_config(&account, &home.to_string_lossy()).dir;
        let places = Places { config: &config, home: &home, own: &self.own_notes() };
        Some(shared_memory(&places, Path::new(&launch.cwd), provider, launch.restrict.as_ref()))
    }

    /// The notes a session on another agent than Claude reads and writes, for as long as the user shares them.
    pub(crate) fn shared_notes(&self, id: &str) -> Option<SharedNotes> {
        if !self.deps.share_memory() {
            return None;
        }
        let folder = self.state.borrow().shared_notes.get(id).cloned()?;
        Some(SharedNotes { folder, before: self.notes_before() })
    }

    /// Where a note that was replaced, corrected or deleted is kept.
    pub(super) fn notes_before(&self) -> PathBuf {
        self.deps.config().data_dir.join("memory-before")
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
